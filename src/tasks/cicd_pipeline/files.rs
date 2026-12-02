use hibana_wasip1_runtime::{
    choreofs::{ChoreoFsObject, FdSpec, ObjectId},
    protocol,
};

const fn read(path: &'static [u8], fd: u8) -> ChoreoFsObject<'static> {
    ChoreoFsObject::readable(
        path,
        ObjectId(fd as u32),
        FdSpec::new(fd, 2),
        b"",
        protocol::FdBinding {
            read: Some(protocol::FdReadRow::Base),
            write: None,
            readdir: None,
        },
    )
}

const fn write(path: &'static [u8], fd: u8) -> ChoreoFsObject<'static> {
    ChoreoFsObject::read_write(
        path,
        ObjectId(fd as u32),
        FdSpec::new(fd, 66),
        b"",
        protocol::FdBinding {
            read: Some(protocol::FdReadRow::Base),
            write: Some(protocol::FdWriteRow::Object),
            readdir: None,
        },
    )
}

pub(super) const PIPELINE_RESULT: ChoreoFsObject<'static> = read(b"service/pipeline_result", 15);

pub const DB: [ChoreoFsObject<'static>; 3] = [
    write(b"service/run_db_migration", 4),
    PIPELINE_RESULT,
    read(b"service/migration_request", 5),
];
pub const SECURITY: [ChoreoFsObject<'static>; 5] = [
    write(b"service/pull_artifacts", 4),
    write(b"service/run_security_scan", 5),
    PIPELINE_RESULT,
    write(b"service/security_verdict", 6),
    read(b"service/security_request", 7),
];
pub const HARD_RELEASE: [ChoreoFsObject<'static>; 6] = [
    write(b"service/pull_artifacts", 4),
    read(b"service/deploy_request", 5),
    PIPELINE_RESULT,
    write(b"service/deploy_to_env", 6),
    write(b"service/run_smoke_tests", 7),
    write(b"service/cutover", 8),
];
pub const HARD_QA: [ChoreoFsObject<'static>; 5] = [
    write(b"service/run_integration_tests", 4),
    write(b"service/run_e2e_tests", 5),
    write(b"service/pull_artifacts", 6),
    PIPELINE_RESULT,
    read(b"service/test_request", 7),
];
pub(super) const RELEASE_REPORT: ChoreoFsObject<'static> = read(b"service/release_report", 13);

pub const MASTER_REPORTS: [ChoreoFsObject<'static>; 20] = [
    read(b"service/security_report", 4),
    read(b"service/migration_report", 5),
    read(b"service/qa_report", 6),
    read(b"service/qa_workspace", 7),
    ChoreoFsObject::writable(
        b"service/build_frontend_first",
        ObjectId(8),
        FdSpec::new(8, 64),
        protocol::FdBinding::write(protocol::FdWriteRow::Object),
    ),
    ChoreoFsObject::writable(
        b"service/build_backend_first",
        ObjectId(9),
        FdSpec::new(9, 64),
        protocol::FdBinding::write(protocol::FdWriteRow::Object),
    ),
    read(b"service/release_workspace", 10),
    ChoreoFsObject::writable(
        b"service/deploy_request",
        ObjectId(11),
        FdSpec::new(11, 64),
        protocol::FdBinding::write(protocol::FdWriteRow::Object),
    ),
    ChoreoFsObject::writable(
        b"service/stop_pipeline",
        ObjectId(12),
        FdSpec::new(12, 64),
        protocol::FdBinding::write(protocol::FdWriteRow::Object),
    ),
    RELEASE_REPORT,
    ChoreoFsObject::writable(
        b"service/publish_release",
        ObjectId(14),
        FdSpec::new(14, 64),
        protocol::FdBinding::write(protocol::FdWriteRow::Object),
    ),
    write(b"service/migration_request", 16),
    write(b"service/rebuild_frontend", 17),
    write(b"service/rebuild_backend", 18),
    write(b"service/test_request", 19),
    ChoreoFsObject::writable(
        b"service/security_request",
        ObjectId(20),
        FdSpec::new(20, 64),
        protocol::FdBinding::write(protocol::FdWriteRow::Object),
    ),
    read(b"service/frontend_build_report", 21),
    read(b"service/backend_build_report", 22),
    write(b"service/retry_frontend_build", 23),
    write(b"service/retry_backend_build", 24),
];

pub const DEVELOPER: [ChoreoFsObject<'static>; 10] = [
    read(b"service/start", 4),
    write(b"service/compile_code", 5),
    write(b"service/run_unit_tests", 6),
    write(b"service/publish_artifact", 7),
    read(b"service/result", 8),
    read(b"service/revise", 9),
    read(b"service/workspace", 10),
    read(b"service/build_verified", 11),
    read(b"service/qa_done", 12),
    read(b"service/qa_revise", 13),
];
pub const HARD_DEVELOPER: [ChoreoFsObject<'static>; 8] = [
    DEVELOPER[0],
    DEVELOPER[1],
    DEVELOPER[2],
    DEVELOPER[3],
    DEVELOPER[5],
    DEVELOPER[6],
    DEVELOPER[7],
    PIPELINE_RESULT,
];
pub const QA: [ChoreoFsObject<'static>; 5] = [
    read(b"service/start", 4),
    write(b"service/pull_artifacts", 5),
    write(b"service/run_integration_tests", 6),
    write(b"service/run_e2e_tests", 7),
    read(b"service/result", 8),
];
pub const RELEASE: [ChoreoFsObject<'static>; 10] = [
    read(b"service/start", 4),
    write(b"service/pull_artifacts", 5),
    write(b"service/deploy_staging", 6),
    write(b"service/run_staging_smoke", 7),
    read(b"service/promote", 8),
    read(b"service/abort", 9),
    write(b"service/deploy_production", 10),
    write(b"service/run_production_smoke", 11),
    read(b"service/staging_ready", 12),
    read(b"service/result", 13),
];
pub const MASTER: [ChoreoFsObject<'static>; 5] = [
    ChoreoFsObject::writable(
        b"service/build_frontend_first",
        ObjectId(4),
        FdSpec::new(4, 64),
        protocol::FdBinding::write(protocol::FdWriteRow::Object),
    ),
    ChoreoFsObject::writable(
        b"service/build_backend_first",
        ObjectId(5),
        FdSpec::new(5, 64),
        protocol::FdBinding::write(protocol::FdWriteRow::Object),
    ),
    read(b"service/result", 6),
    read(b"service/qa_report", 7),
    ChoreoFsObject::writable(
        b"service/repair",
        ObjectId(8),
        FdSpec::new(8, 64),
        protocol::FdBinding::write(protocol::FdWriteRow::Object),
    ),
];
