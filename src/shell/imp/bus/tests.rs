use super::*;

struct PairedInstrumentInput(Vec<u8>);

impl hibana::runtime::wire::WireEncode for PairedInstrumentInput {
    fn encode_into(&self, output: &mut [u8]) -> Result<usize, hibana::runtime::wire::CodecError> {
        output
            .get_mut(..self.0.len())
            .ok_or(hibana::runtime::wire::CodecError::Truncated)?
            .copy_from_slice(&self.0);
        Ok(self.0.len())
    }
}

impl hibana::runtime::wire::WirePayload for PairedInstrumentInput {
    const SCHEMA_ID: u32 = 0x0f10_0002;
    type Decoded<'a> = hibana::runtime::wire::ReceivedPayload<'a, Self>;

    fn validate_payload(
        input: hibana::runtime::wire::Payload<'_>,
    ) -> Result<(), hibana::runtime::wire::CodecError> {
        serde_json::from_slice::<Value>(input.as_bytes())
            .map(|_| ())
            .map_err(|_| hibana::runtime::wire::CodecError::Malformed)
    }

    fn decode_validated_payload<'a>(
        input: hibana::runtime::wire::ReceivedPayload<'a, Self>,
    ) -> Self::Decoded<'a> {
        input
    }
}

impl SimulatorOperation<2> for PairedInstrumentInput {
    const RPC: (&'static str, &'static str) = ("A", "inspect");
    const ARGUMENT_FIELD: Option<&'static str> = Some("arguments");
}

#[hibana_runtime::main]
#[test]
async fn submitted_resources_preserve_receipts_and_allow_pending_io_continuations()
-> ShellResult<()> {
    use hibana::{
        g,
        runtime::{SessionKitStorage, ids::SessionId, program::project},
    };

    type First = g::Msg<1, PairedInstrumentInput>;
    type Second = g::Msg<2, PairedInstrumentInput>;
    type Continuation = g::Msg<3, bool>;
    let source = g::seq(
        g::par(g::send::<1, 2, First>(), g::send::<1, 3, Second>()),
        g::send::<2, 4, Continuation>(),
    );
    let sender_program = project::<1>(&source);
    let first_program = project::<2>(&source);
    let second_program = project::<3>(&source);
    let next_program = project::<4>(&source);
    let arguments = br#"{"arguments":{"target":7},"receipt":9}"#;

    for (other, accepted) in [
        (arguments.as_slice(), true),
        (
            br#"{ "receipt": 9, "arguments": {"target": 7} }"#.as_slice(),
            true,
        ),
        (
            br#"{"arguments":{"target":8},"receipt":9}"#.as_slice(),
            false,
        ),
    ] {
        let (mut connection, _, _) = Bus::open([], []);
        let (bus, simulator) = connection.split();
        let mut slab = [0; 32768];
        let mut storage = SessionKitStorage::uninit();
        let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
        let session = SessionId::new(19);
        let mut sender = rv.enter(session, &sender_program)?;
        let mut first = rv.enter(session, &first_program)?;
        let mut second = rv.enter(session, &second_program)?;
        let mut next = rv.enter(session, &next_program)?;
        sender
            .send::<First>(&PairedInstrumentInput(arguments.to_vec()))
            .await?;
        sender
            .send::<Second>(&PairedInstrumentInput(other.to_vec()))
            .await?;
        let receipts = [
            first.recv::<First>().await?.into(),
            second.recv::<Second>().await?.into(),
        ];
        let submitted = simulator.submit_resources(receipts);
        if !accepted {
            assert!(submitted.is_err());
            assert!(bus.connection(|c| c.outgoing.is_empty()
                && c.responses.is_empty()
                && c.sequence == 0));
            continue;
        }

        let mut effect = core::pin::pin!(submitted?);
        // The accepted physical request is queued before polling its reply.
        let requests = bus.connection(|c| c.outgoing.drain(..).collect::<Vec<_>>());
        assert_eq!(requests.len(), 1);
        let request = serde_json::Deserializer::from_slice(&requests[0].0)
            .into_iter::<Value>()
            .last()
            .unwrap()
            .unwrap();
        assert_eq!(request["type"], "execute");
        assert_eq!(request["agent"], "A");
        assert_eq!(request["tool"], "inspect");
        assert_eq!(request["arguments"], json!({"target":7}));
        assert!(poll_fn(|cx| Poll::Ready(effect.as_mut().poll(cx).is_pending())).await);

        // Both receive borrows were consumed. The resource owner can perform
        // the source's independent continuation while that same I/O is pending.
        first.send::<Continuation>(&true).await?;
        assert!(next.recv::<Continuation>().await?);
        let id = request["id"].as_u64().unwrap();
        bus.respond(id, json!({"actual":"paired instrument result"}))?;
        assert_eq!(effect.await, json!({"actual":"paired instrument result"}));
        assert!(bus.connection(|c| c.responses.is_empty() && c.sequence == 1));
    }
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn diagnostic_observation_does_not_wake_its_own_producer() -> ShellResult<()> {
    let (bus, _, _) = Bus::open([], []);
    let polls = Cell::new(0);
    let result = hibana_runtime::race(
        async {
            poll_fn(|cx| {
                polls.set(polls.get() + 1);
                bus.connection(|connection| connection.output_waiter = Some(cx.waker().clone()));
                bus.observe(json!({"type":"observation"}));
                assert!(bus.connection(|connection| connection.output_waiter.is_some()));
                Poll::<std::io::Result<()>>::Pending
            })
            .await
        },
        hibana_runtime::host::deadline(std::time::Duration::from_millis(5)),
    )
    .await;
    assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::TimedOut);
    // Only initial entry and the independent timer can poll this producer.
    assert!(
        polls.get() <= 2,
        "diagnostic feedback caused {} polls",
        polls.get()
    );
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn observations_deliver_transport_evidence_without_waiting_for_an_rpc() -> ShellResult<()> {
    use hibana::{
        g,
        runtime::{SessionKitStorage, ids::SessionId, program::project},
    };
    type Message = g::Msg<1, u32>;
    let source = g::send::<1, 2, Message>();
    let program = project::<1>(&source);
    let (bus, _, _) = Bus::open([], []);
    let mut slab = [0; 8192];
    let mut storage = SessionKitStorage::uninit();
    let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
    let mut sender = rv.enter(SessionId::new(17), &program)?;
    sender.send::<Message>(&42).await?;
    bus.observe(json!({"type":"observation"}));
    assert!(bus.transport.take_observations().next().is_none());
    let pending = bus
        .connection(|connection| connection.outgoing.pop_front())
        .unwrap();
    assert!(pending.1.is_none());
    let records = serde_json::Deserializer::from_slice(&pending.0)
        .into_iter::<Value>()
        .map(|value| value.unwrap())
        .collect::<Vec<_>>();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0]["type"], "protocol_frame");
    assert_eq!(records[0]["action"], "send");
    assert_eq!(records[1], json!({"type":"observation"}));
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn an_unpolled_effect_releases_the_endpoint_without_issuing_an_rpc() -> ShellResult<()> {
    use hibana::{
        g,
        runtime::{
            SessionKitStorage,
            ids::SessionId,
            program::project,
            wire::{CodecError, Payload, ReceivedPayload, WireEncode, WirePayload},
        },
    };

    struct Input;
    impl WireEncode for Input {
        fn encode_into(&self, output: &mut [u8]) -> Result<usize, CodecError> {
            b'7'.encode_into(output)
        }
    }
    impl WirePayload for Input {
        const SCHEMA_ID: u32 = 0x0f10_0001;
        type Decoded<'a> = ReceivedPayload<'a, Self>;
        fn validate_payload(input: Payload<'_>) -> Result<(), CodecError> {
            u8::validate_payload(input)
        }
        fn decode_validated_payload<'a>(input: ReceivedPayload<'a, Self>) -> Self::Decoded<'a> {
            input
        }
    }
    impl SimulatorOperation for Input {
        const RPC: (&'static str, &'static str) = ("A", "inspect");
    }

    type Request = g::Msg<1, Input>;
    type Check = g::Msg<2, bool>;
    let source = g::seq(g::send::<1, 2, Request>(), g::send::<1, 2, Check>());
    let sender_program = project::<1>(&source);
    let receiver_program = project::<2>(&source);
    let (mut connection, _, _) = Bus::open([], []);
    let (bus, simulator) = connection.split();
    let mut slab = [0; 16384];
    let mut storage = SessionKitStorage::uninit();
    let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
    let session = SessionId::new(17);
    let mut sender = rv.enter(session, &sender_program)?;
    let mut receiver = rv.enter(session, &receiver_program)?;
    sender.send::<Request>(&Input).await?;
    sender.send::<Check>(&false).await?;
    let effect = simulator.apply(receiver.recv::<Request>().await?);
    assert!(!receiver.recv::<Check>().await?);
    drop(effect);
    assert!(bus.connection(|c| c.outgoing.is_empty() && c.responses.is_empty() && c.sequence == 0));
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn losing_a_borrowed_effect_race_preserves_the_original_rpc() -> ShellResult<()> {
    let (bus, _, _) = Bus::open([], []);
    let mut effect = bus.rpc("A", "inspect", json!({"target":7}));
    let result = hibana_runtime::race(
        async { (&mut effect).await.map(Some).map_err(ShellError::message) },
        async { Ok(None) },
    )
    .await?;
    assert!(result.is_none());
    let requests = bus.connection(|c| c.outgoing.drain(..).collect::<Vec<_>>());
    assert_eq!(requests.len(), 1);
    let request = serde_json::Deserializer::from_slice(&requests[0].0)
        .into_iter::<Value>()
        .last()
        .unwrap()
        .unwrap();
    let id = request["id"].as_u64().unwrap();
    bus.respond(id, json!({"actual":"original result"}))?;
    assert_eq!(
        effect.await.map_err(ShellError::message)?,
        json!({"actual":"original result"})
    );
    assert!(bus.connection(|c| c.responses.is_empty() && c.sequence == 1));
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn native_world_peer_uses_the_actual_rpc_queue_and_receipts() -> ShellResult<()> {
    struct Echo;
    impl Domain for Echo {
        async fn execute(
            &self,
            agent: &'static str,
            tool: &'static str,
            arguments: Value,
        ) -> Result<Value, String> {
            Ok(json!({"agent":agent,"tool":tool,"arguments":arguments}))
        }
    }
    let (mut connection, _, _) = Bus::open(["A", "B"], []);
    let (bus, simulator) = connection.split();
    async {
        let value = simulator
            .execute("A", "inspect", json!({"input":1}))
            .await
            .map_err(ShellError::message)?;
        assert_eq!(
            value,
            json!({"agent":"A","tool":"inspect","arguments":{"input":1}})
        );
    };
    async {
        let value = simulator
            .execute("B", "inspect", json!({"input":2}))
            .await
            .map_err(ShellError::message)?;
        assert_eq!(
            value,
            json!({"agent":"B","tool":"inspect","arguments":{"input":2}})
        );
    };
    async {
        bus.fixture_peer::<2>(&Echo, &["inspect"]).await?;
    };
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn cancelled_emit_still_flushes_capture_checkpoint_and_final_receipt() -> ShellResult<()> {
    for partial in [false, true] {
        let (bus, mut owner, _) = Bus::open([], []);
        let (reader, writer) = std::os::unix::net::UnixStream::pair()?;
        let mut input = Io::new(reader.into())?;
        let mut output = Io::new(writer.into())?;
        let first = json!({"type":"terminal", "stdout":"x".repeat(1024 * 1024)});
        let mut expected = serde_json::to_vec(&first).unwrap();
        expected.push(b'\n');

        hibana_runtime::race(bus.emit(first), async {
            if partial {
                hibana_runtime::race(owner.flush_output(&bus, &mut output), async { Ok(()) })
                    .await?;
            }
            Ok(())
        })
        .await?;
        if partial {
            assert!(owner.output_offset > 0);
            assert!(owner.output_offset < owner.output_bytes.len());
            assert!(owner.output_receipt.is_some());
        } else {
            assert_eq!(owner.output_offset, 0);
            assert_eq!(bus.connection(|connection| connection.outgoing.len()), 1);
        }
        assert!(bus.connection(|connection| connection.responses.is_empty()));

        for value in [
            json!({"type":"protocol_capture", "producer":0,"ordinal":7}),
            json!({"type":"protocol_checkpoint", "producer":0,"checkpoint":8}),
        ] {
            expected.extend(serde_json::to_vec(&value).unwrap());
            expected.push(b'\n');
            bus.observe(value);
        }
        let verdict = json!({"type":"run_result", "status":"failed"});
        expected.extend(serde_json::to_vec(&verdict).unwrap());
        expected.push(b'\n');
        let ((), (), received) = async {
            async {
                bus.emit(verdict).await?;
            };
            async {
                hibana_runtime::yield_now().await;
                owner.flush_output(&bus, &mut output).await?;
                drop(output);
            };
            async {
                let mut received = Vec::new();
                let mut bytes = [0; 4096];
                loop {
                    let count = input.read(&mut bytes).await?;
                    if count == 0 {
                        break;
                    }
                    received.extend_from_slice(&bytes[..count]);
                }
                Ok(received)
            };
        }
        .await?;
        assert_eq!(received, expected, "partial={partial}");
        assert!(bus.connection(|connection| connection.responses.is_empty()));
        assert!(bus.connection(|connection| connection.outgoing.is_empty()));
        assert!(owner.output_receipt.is_none());
    }
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn cancelled_output_keeps_its_prefix_before_queued_checkpoint_and_verdict() -> ShellResult<()>
{
    let (bus, mut owner, _) = Bus::open([], []);
    let (reader, writer) = std::os::unix::net::UnixStream::pair()?;
    let mut input = Io::new(reader.into())?;
    let mut output = Io::new(writer.into())?;
    let first = json!({"type":"observation","text":"x".repeat(1024 * 1024)});
    let mut expected = serde_json::to_vec(&first).unwrap();
    expected.push(b'\n');
    bus.observe(first);
    hibana_runtime::race(owner.flush_output(&bus, &mut output), async { Ok(()) }).await?;
    assert!(owner.output_offset > 0);
    assert!(owner.output_offset < owner.output_bytes.len());
    for value in [
        json!({"type":"protocol_checkpoint","producer":0,"checkpoint":7}),
        json!({"type":"run_result","status":"complete"}),
    ] {
        expected.extend(serde_json::to_vec(&value).unwrap());
        expected.push(b'\n');
        bus.observe(value);
    }
    let ((), received) = async {
        async move {
            owner.flush_output(&bus, &mut output).await?;
            drop(output);
        };
        async {
            let mut received = Vec::new();
            let mut bytes = [0; 4096];
            loop {
                let count = input.read(&mut bytes).await?;
                if count == 0 {
                    break;
                }
                received.extend_from_slice(&bytes[..count]);
            }
            Ok(received)
        };
    }
    .await?;
    assert_eq!(received, expected);
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn failed_output_cannot_be_reopened_by_a_final_verdict() -> ShellResult<()> {
    let (bus, mut owner, _) = Bus::open([], []);
    let (reader, writer) = std::os::unix::net::UnixStream::pair()?;
    drop(reader);
    let mut output = Io::new(writer.into())?;
    bus.observe(json!({"type":"observation"}));
    assert!(owner.flush_output(&bus, &mut output).await.is_err());
    assert!(owner.output.is_none());
    assert!(owner.finish(&bus, Ok(()), None).await.is_err());
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn identical_concurrent_effect_arguments_keep_distinct_rpc_replies() -> ShellResult<()> {
    let (mut connection, _, _) = Bus::open([], []);
    let (bus, simulator) = connection.split();
    async {
        let value = simulator
            .execute("A", "inspect", json!({"target": 7}))
            .await
            .map_err(ShellError::message)?;
        assert_eq!(value, json!("first"));
    };
    async {
        let value = simulator
            .execute("A", "inspect", json!({"target": 7}))
            .await
            .map_err(ShellError::message)?;
        assert_eq!(value, json!("second"));
    };
    async {
        hibana_runtime::yield_now().await;
        let requests =
            bus.connection(|connection| connection.outgoing.drain(..).collect::<Vec<_>>());
        assert_eq!(requests.len(), 2);
        let first = serde_json::Deserializer::from_slice(&requests[0].0)
            .into_iter::<Value>()
            .last()
            .unwrap()
            .unwrap();
        let second = serde_json::Deserializer::from_slice(&requests[1].0)
            .into_iter::<Value>()
            .last()
            .unwrap()
            .unwrap();
        assert_eq!(first["arguments"], second["arguments"]);
        assert_ne!(first["id"], second["id"]);
        bus.respond(second["id"].as_u64().unwrap(), json!("second"))?;
        bus.respond(first["id"].as_u64().unwrap(), json!("first"))?;
    };
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn output_receipt_waits_for_actual_write_completion() -> ShellResult<()> {
    let (bus, _, _) = Bus::open([], []);
    async {
        bus.emit(json!({"type": "exit", "status": 0})).await?;
    };
    async {
        hibana_runtime::yield_now().await;
        let (values, flushed) = bus
            .connection(|connection| connection.outgoing.pop_front())
            .unwrap();
        let value = serde_json::Deserializer::from_slice(&values)
            .into_iter::<Value>()
            .last()
            .unwrap()
            .unwrap();
        assert_eq!(value["type"], "exit");
        bus.respond(flushed.unwrap(), Value::Null)?;
    };
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn cancelling_one_rpc_removes_only_its_own_receipt() -> ShellResult<()> {
    let (bus, _, _) = Bus::open([], []);
    let (id, cancelled) = bus.reply()?;
    let (retained_id, retained) = bus.reply()?;
    hibana_runtime::race(cancelled, async { Value::Null }).await;
    assert!(bus.respond(id, json!("late")).is_err());
    bus.respond(retained_id, json!("live"))?;
    assert_eq!(retained.await, json!("live"));
    assert!(bus.connection(|connection| connection.responses.is_empty()));
    Ok(())
}

#[hibana_runtime::main]
#[test]
async fn duplicate_rpc_reply_cannot_replace_the_first_value() -> ShellResult<()> {
    let (bus, _, _) = Bus::open([], []);
    let (id, mut receipt) = bus.reply()?;
    bus.respond(id, json!("first"))?;
    assert!(bus.respond(id, json!("replacement")).is_err());
    assert_eq!((&mut receipt).await, json!("first"));
    assert!(bus.respond(id, json!("replay")).is_err());
    Ok(())
}
