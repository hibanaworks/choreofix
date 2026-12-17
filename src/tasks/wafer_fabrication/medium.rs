//! Medium wafer fabrication using the shared instrument contracts.
use super::instruments::*;
use choreofix::shell::{
    global::{Exit, FileExit, Loan, file_metadata, private_io},
    imp::review_reply::ReviewReply,
};
use hibana::{
    g::{self, Message},
    runtime::program::Projectable,
};
const TERMINAL: u8 = 5;
const LITHO: u8 = 9;
const LITHO_INBOX: u8 = 10;
const LITHO_FILES: u8 = 11;
const LITHO_TERM: u8 = 12;
const DEP: u8 = 13;
const DEP_INBOX: u8 = 14;
const DEP_FILES: u8 = 15;
const DEP_TERM: u8 = 16;
const ETCH: u8 = 17;
const ETCH_INBOX: u8 = 18;
const ETCH_FILES: u8 = 19;
const ETCH_TERM: u8 = 20;
const CONTROL: u8 = 22;
const CONTROL_FILE: u8 = 23;
const CONTROL_FILES: u8 = 24;
const CONTROL_TERM: u8 = 25;
const MEASURER: u8 = 28;
const MEASURE_FILE: u8 = 29;
const MEASURE_FILES: u8 = 30;
const MEASURE_TERM: u8 = 31;
const ETCH_OPERATOR: u8 = 33;
const SENSOR: u8 = 37;
const METER: u8 = 38;
const MONITOR_INPUT: u8 = 40;
const RIE: u8 = 44;
const ETCH_POWER: u8 = 45;
const PATTERN_WAFER: u8 = 46;
const PROBE: u8 = 35;
type SampleResult<'a> = g::Msg<74, &'a [u8]>;
type FabReady<'a, const FAB: u8> = g::Msg<FAB, &'a [u8]>;
type Confirmation<'a, const LABEL: u8> = g::Msg<LABEL, WaferReading<'a, MONITOR>>;
const CONFIRM_LITHO: u8 = 40;
const CONFIRM_DEP: u8 = 41;
const CONFIRM_ETCH: u8 = 42;
const ALL_VALIDATED: u8 = 43;

type Profile = g::Msg<ETCH_PROFILE, InstrumentRequest<ETCH_PROFILE>>;
type ProfileReading<'a> = g::Msg<93, &'a [u8]>;
type ProfilePassed<'a> = g::Msg<94, ReviewReply<'a, true>>;
type ProfileFailed<'a> = g::Msg<95, ReviewReply<'a, false>>;
type RequestReport = g::Msg<97, InstrumentRequest<CD>>;
type PatternReport<'a> = g::Msg<98, &'a [u8]>;
type ClearedPattern<'a> = g::Msg<99, ReviewReply<'a, true>>;
type ReleasePattern = g::Msg<100, InstrumentRequest<ETCH_ENDPOINT>>;
type PatternInputClosed = g::Msg<239, i32>;
type PatternResultClosed = g::Msg<241, i32>;
type ReadExposed = g::Msg<247, hibana_wasip1_runtime::protocol::FdReadReq>;
type ReadDose = g::Msg<248, hibana_wasip1_runtime::protocol::FdReadReq>;
type ReadProfile = g::Msg<249, hibana_wasip1_runtime::protocol::FdReadReq>;
type ReadPattern = g::Msg<255, hibana_wasip1_runtime::protocol::FdReadReq>;
// Genuine guest reader closure;237 is reused on distinct result-reader edges.
type PublishedReaderClosed = g::Msg<237, i32>;
type PatternReadyClosed = g::Msg<245, i32>;
// The independent empty reader reply has its own private contract. Actual
// Pattern material keeps FabReady<10>; both carry their original byte slice.
type PatternReadyEof<'a> = g::Msg<204, &'a [u8]>;
type PatternMeasurementsClosed = g::Msg<246, i32>;
type MountedWafer<'a, const ROLE: u8> = g::Msg<96, hibana::Endpoint<'a, ROLE>>;
// The actual EtchResident50 visit transfer has its own private contract.
// Both physical handoffs stay unchanged; label96 remains PatternWafer46.
type EtchResidentTransfer<'a> = g::Msg<201, hibana::Endpoint<'a, ETCH_RESIDENT>>;
type ReadAlignment = g::Msg<DEPOSITOR_ALIGNMENT, InstrumentRequest<DEPOSITOR_ALIGNMENT>>;
type AlignmentReading<'a> = g::Msg<102, &'a [u8]>;
type AlignmentPassed<'a> = g::Msg<103, ReviewReply<'a, true>>;
type AlignmentFailed<'a> = g::Msg<104, ReviewReply<'a, false>>;
type FilmNotice<'a> = g::Msg<106, &'a [u8]>;
type FilmClosed = g::Msg<107, i32>;
type RequestFilmReport = g::Msg<108, InstrumentRequest<THICKNESS>>;
type FilmReport<'a> = g::Msg<109, &'a [u8]>;
type ReadFilmReport = g::Msg<110, InstrumentRequest<THICKNESS>>;
type FilmDone = g::Msg<111, i32>;
type ReleaseFilm = g::Msg<105, InstrumentRequest<DEPOSITOR_ALIGNMENT>>;
type Stress = g::Msg<FILM_STRESS, InstrumentRequest<FILM_STRESS>>;
type StressReading<'a> = g::Msg<122, &'a [u8]>;
type StressPassed<'a> = g::Msg<123, ReviewReply<'a, true>>;
type StressFailed<'a> = g::Msg<124, ReviewReply<'a, false>>;
type EtcherClosed = g::Msg<126, i32>;
type EtcherStressClosed = g::Msg<127, i32>;
type EtcherMonitoringClosed = g::Msg<128, i32>;
type EtcherPowerClosed = g::Msg<129, i32>;
type EtchCalibrated<'a> = g::Msg<130, ReviewReply<'a, true>>;
type ReleaseEtch = g::Msg<131, InstrumentRequest<FILM_STRESS>>;
type EtchNotice<'a> = g::Msg<132, &'a [u8]>;
type EtchReleaseClosed = g::Msg<133, i32>;
type EtchNoticeClosed = g::Msg<134, i32>;
type RequestProfileReport = g::Msg<135, InstrumentRequest<PROFILE>>;
type EtchProfileReport<'a> = g::Msg<136, &'a [u8]>;
type EtchMeasurementsClosed = g::Msg<137, i32>;
type ReadEtchReport = g::Msg<138, InstrumentRequest<PROFILE>>;
type ValidationExit = g::Msg<139, i32>;
type ValidationClosed = g::Msg<140, i32>;
type PublicationResult<'a> = g::Msg<141, &'a [u8]>;
type Validated<'a> = g::Msg<142, &'a [u8]>;
type ReadValidation = g::Msg<143, InstrumentRequest<MONITOR>>;
type ReadFabricationValidation<const LABEL: u8> = g::Msg<LABEL, InstrumentRequest<MONITOR>>;
type FabricationValidation<'a, const LABEL: u8> = g::Msg<LABEL, &'a [u8]>;
type ValidationReadClosed<const LABEL: u8> = g::Msg<LABEL, i32>;
const LITHO_VALIDATION_EXIT: u8 = 153;
const DEP_VALIDATION_EXIT: u8 = 154;
const ETCH_VALIDATION_EXIT: u8 = 155;
type IntegrationExit = g::Msg<144, i32>;
type ReferenceMounted<'a> = g::Msg<146, ReviewReply<'a, true>>;
type ReferenceDenied<'a> = g::Msg<147, ReviewReply<'a, false>>;
type ReferenceStage<'r> = g::Msg<148, hibana::Endpoint<'r, STAGE>>;
type ReferenceClosed = g::Msg<149, i32>;
type OverlayClosed = g::Msg<150, i32>;
type OverlayReceipt<'a> = g::Msg<151, ReviewReply<'a, true>>;
type OverlayMissing<'a> = g::Msg<181, ReviewReply<'a, false>>;
// The two independent inspection destinations use distinct private contracts.
type FilmOverlayReceipt<'a> = g::Msg<202, ReviewReply<'a, true>>;
type FilmOverlayMissing<'a> = g::Msg<203, ReviewReply<'a, false>>;
type ReferenceChecksClosed = g::Msg<152, i32>;
type FilmIntegrity = g::Msg<FILM_INTEGRITY, InstrumentRequest<FILM_INTEGRITY>>;
type FilmInspection<'a> = g::Msg<156, &'a [u8]>;
type EtchInspection<'a> = g::Msg<157, &'a [u8]>;
type PublishDisposition<'a> = g::Msg<158, &'a [u8]>;
type DispositionPublished<'a> = g::Msg<159, &'a [u8]>;
type ReadDisposition<'a, const LABEL: u8> = g::Msg<LABEL, &'a [u8]>;
type LotDisposition<'a, const LABEL: u8> = g::Msg<LABEL, &'a [u8]>;
const LITHO_DISPOSITION: u8 = 160;
const DEP_DISPOSITION: u8 = 161;
const ETCH_DISPOSITION: u8 = 162;
type CdStage<'r> = g::Msg<164, hibana::Endpoint<'r, STAGE>>;
type CdClosed = g::Msg<165, i32>;
type ThicknessStage<'r> = g::Msg<167, hibana::Endpoint<'r, STAGE>>;
type ThicknessReady<'a> = g::Msg<168, ReviewReply<'a, true>>;
type ThicknessDenied<'a> = g::Msg<169, ReviewReply<'a, false>>;
type DatumPassed<'a> = g::Msg<170, ReviewReply<'a, true>>;
type DatumFailed<'a> = g::Msg<171, ReviewReply<'a, false>>;
type ValidationPublished<'a> = g::Msg<177, ReviewReply<'a, true>>;
type ValidationRefused<'a> = g::Msg<178, ReviewReply<'a, false>>;
type ValidationPublicationsClosed = g::Msg<179, i32>;
type CrossReferenceExit = g::Msg<180, i32>;
type ReferenceValidationRefused<'a> = g::Msg<182, ReviewReply<'a, false>>;
type CdValidationRefused<'a> = g::Msg<183, ReviewReply<'a, false>>;
type ThicknessValidationRefused<'a> = g::Msg<184, ReviewReply<'a, false>>;
type ThicknessClosed = g::Msg<185, i32>;
type ExposureCompletion<'a> = g::Msg<186, &'a [u8]>;
// Actual private physical Exposure bytes are published inside its transaction;
// the independent public reader uses the real data owner below.
type ExposurePublication<'a> = g::Msg<242, &'a [u8]>;
type ProfileCompletion<'a> = g::Msg<187, &'a [u8]>;
// The actual Dose result sent privately to the held Stage has a distinct
// selector from its independently published public result to DATA71.
type DoseCompletion<'a> = g::Msg<240, &'a [u8]>;
type DoseResultClosed = g::Msg<188, i32>;
type ProfileResultClosed = g::Msg<189, i32>;
type ExposureResultClosed = g::Msg<190, i32>;
type PatternMaterialClosed = g::Msg<191, i32>;
const REFERENCE_FILE: u8 = 56;
const FINAL_CD_FILE: u8 = 57;
const THICKNESS_FILE: u8 = 58;
const REFERENCE_FILE_DATA: u8 = 59;
const FINAL_CD_FILE_DATA: u8 = 60;
const THICKNESS_FILE_DATA: u8 = 61;
const ETCH_CALIBRATION_FILE: u8 = 62;
const ETCH_CALIBRATION_DATA: u8 = 63;
const PUBLISHER: u8 = 64;
const PHOTO_FINISH_FILE: u8 = 65;
const PHOTO_FINISH_DATA: u8 = 66;
const CVD_OPERATOR: u8 = 67;
const PATTERN_READY_FILE: u8 = 68;
const DOSE_RESULT_FILE: u8 = 69;
const PROFILE_RESULT_FILE: u8 = 70;
const DOSE_RESULT_DATA: u8 = 71;
const PROFILE_RESULT_DATA: u8 = 72;
const FILM_MEASURE_FILE: u8 = 73;
const PATTERN_READY_METADATA: u8 = 74;
const FILM_MEASURE_METADATA: u8 = 75;
const DOSE_OBJECT_METADATA: u8 = 76;
const PROFILE_OBJECT_METADATA: u8 = 77;
const EXPOSURE_RESULT_DATA: u8 = 80;
const FAB_FILES: u8 = 49;
const ETCH_RESIDENT: u8 = 50;
const ETCH_MEASURE_FILE: u8 = 51;
const ETCH_MEASURE_FILES: u8 = 52;
const DOSE_MONITOR: u8 = 53;
const PATTERN_CHECK: u8 = 54;
const PATTERN_FILES: u8 = 55;

const GROWN_DATA: u8 = 78;
const ALIGNMENT_DATA: u8 = 79;
const FILM_GROWTH_DATA: u8 = 82;
const FILM_RESULT_DATA: u8 = 83;
const FILM_RESULT_PRODUCER: u8 = 81;
const ACTUAL_ALIGNMENT_RESULT: u16 = 1522;
const ACTUAL_LOAD_CONTINUATION: u16 = 1524;
const ACTUAL_FILM_MATERIAL: u16 = 1525;
const ACTUAL_ETCH_LOAD_RESULT: u16 = 1529;
type GrownClosed = g::Msg<192, i32>;
// Existing DATA78->82 material EOF, distinct from public78->14 EOF.
type GrowthMaterialClosed = g::Msg<200, i32>;
type AlignmentResultClosed = g::Msg<193, i32>;
type GrowthCompletion<'a> = g::Msg<194, &'a [u8]>;
type ReadGrown = g::Msg<195, hibana_wasip1_runtime::protocol::FdReadReq>;
type ReadAlignmentResult = g::Msg<196, hibana_wasip1_runtime::protocol::FdReadReq>;
type GrownReaderClosed = g::Msg<197, i32>;
type AlignmentReaderClosed = g::Msg<198, i32>;
type ReadFilmReading = g::Msg<199, hibana_wasip1_runtime::protocol::FdReadReq>;
type FilmReaderClosed = g::Msg<237, i32>;
type AlignmentProducerClosed = g::Msg<238, i32>;
type AlignmentInputClosed = g::Msg<243, i32>;
type ProbeInputClosed = g::Msg<244, i32>;
type GrowthMaterial<'a> = g::Msg<250, &'a [u8]>;
type FilmGrowthClosed = g::Msg<251, i32>;
type MeasurementCompletion<'a> = g::Msg<252, &'a [u8]>;
type FilmResultClosed = g::Msg<253, i32>;
// Real internal material data read; public195 remains the guest's fd_read.
type MaterialRead = g::Msg<254, ()>;

const ACTUAL_RATE_RESULT: u16 = 1527;
const ACTUAL_DEPOSITION_EXIT: u16 = 1528;
type FilmUnreleased = g::Msg<112, i32>;

fn guarded_pattern_ready() -> impl Projectable + Copy {
    let ready = g::seq(
        g::send::<PATTERN_READY_FILE, PHOTO_FINISH_DATA, ReleasePattern>(),
        g::send::<PHOTO_FINISH_DATA, MEASURE_FILE, FabReady<LITHO_INBOX>>(),
    );
    let measured = g::seq(
        g::send::<MEASURE_FILE, METROLOGY, Dimension<CD>>(),
        g::send::<METROLOGY, MEASURE_FILE, Reading<CD>>(),
    );
    let report = g::seq(
        g::send::<MEASURE_FILE, METROLOGY, RequestReport>(),
        g::send::<METROLOGY, CONTROL_FILE, PatternReport>(),
    );
    let work = g::seq(ready, g::seq(measured.roll(), report.roll()));
    g::route(work, work).resolve::<1531>()
}

fn pattern_material_closed() -> impl Projectable + Copy {
    let closed = g::seq(
        g::send::<RIE, PLASMA_INPUT, PatternInputClosed>(),
        g::seq(
            g::send::<RIE, ETCH_POWER, PatternMaterialClosed>(),
            g::seq(
                g::send::<ETCH_POWER, MONITOR, PatternMaterialClosed>(),
                g::send::<MONITOR, PHOTO_FINISH_DATA, PatternMaterialClosed>(),
            ),
        ),
    );
    g::seq(
        closed,
        g::send::<RIE, ETCH_OPERATOR, MountedWafer<PATTERN_WAFER>>(),
    )
}

// Candidate51, unverified. Actual A/Exit branch knowledge stays in one choice.
// Two mutually exclusive Rate/E paths retain their actual A transaction;
// duplicating a pure constructor does not add a message to an executed path.
fn actual_alignment_request_head() -> impl Projectable + Copy {
    g::seq(
        g::send::<DEP_INBOX, CVD_STAGE, ReadAlignment>(),
        g::seq(
            g::send::<PROBE, MONITOR_INPUT, FileExit>(),
            g::seq(
                g::send::<CVD_STAGE, STEPPER, ReadAlignment>(),
                g::send::<STEPPER, DOSE_MONITOR, ReadAlignment>(),
            ),
        ),
    )
}

fn actual_probe_input_closed() -> impl Projectable + Copy {
    g::seq(
        g::send::<CVD_STAGE, PROBE, ProbeInputClosed>(),
        g::send::<PROBE, MONITOR_INPUT, ProbeInputClosed>(),
    )
}

fn actual_alignment_input_closed() -> impl Projectable + Copy {
    g::seq(
        g::send::<CVD_STAGE, STEPPER, AlignmentInputClosed>(),
        g::send::<STEPPER, DOSE_MONITOR, AlignmentInputClosed>(),
    )
}

fn actual_midload_exit() -> impl Projectable + Copy {
    // This terminates the actual DEP/Probe input, so the existing final244
    // status is sent here exactly once. It is not another A visit close241.
    g::seq(
        g::send::<DEP_INBOX, CVD_STAGE, Exit>(),
        g::seq(
            actual_probe_input_closed(),
            g::send::<CVD_STAGE, FILM_GROWTH_DATA, Grown>(),
        ),
    )
}
fn bootstrap<const PHOTO_OWNER: u8, const RIE_OWNER: u8>() -> impl Projectable + Copy {
    let photo = g::seq(
        g::send::<LITHO_FILES, STEPPER, Loan<LITHO_INBOX>>(),
        g::seq(
            g::send::<LITHO_FILES, PHOTO_OWNER, Loan<PHOTO_FINISH_FILE>>(),
            g::seq(
                g::seq(
                    g::send::<LITHO_FILES, SENSOR, Loan<MONITOR>>(),
                    g::seq(
                        g::send::<LITHO_FILES, CVD_OPERATOR, Loan<PHOTO_FINISH_DATA>>(),
                        g::send::<LITHO_FILES, CVD_OPERATOR, Loan<PATTERN_READY_FILE>>(),
                    ),
                ),
                g::seq(
                    g::send::<LITHO_FILES, CVD_OPERATOR, Loan<DOSE_RESULT_FILE>>(),
                    g::seq(
                        g::send::<LITHO_FILES, CVD_OPERATOR, Loan<PROFILE_RESULT_FILE>>(),
                        g::seq(
                            g::send::<LITHO_FILES, CVD_OPERATOR, Loan<DOSE_RESULT_DATA>>(),
                            g::send::<LITHO_FILES, CVD_OPERATOR, Loan<PROFILE_RESULT_DATA>>(),
                        ),
                    ),
                ),
            ),
        ),
    );
    let photo = g::seq(
        g::send::<LITHO_FILES, FAB_FILES, Loan<DOSE_MONITOR>>(),
        photo,
    );
    let dep = g::seq(
        g::send::<DEP_FILES, CVD_STAGE, Loan<DEP_INBOX>>(),
        g::send::<SENSOR, CVD_STAGE, Loan<PROBE>>(),
    );
    let pattern = g::seq(
        g::send::<ETCH_POWER, RIE_OWNER, Loan<RIE>>(),
        g::seq(
            g::send::<ETCH_OPERATOR, CVD_OPERATOR, Loan<PLASMA_INPUT>>(),
            g::seq(
                g::send::<ETCH_POWER, RIE_OWNER, Loan<ETCH_RESIDENT>>(),
                g::seq(
                    g::send::<ETCH_OPERATOR, CVD_OPERATOR, Loan<ETCH_POWER>>(),
                    g::seq(
                        g::send::<PATTERN_FILES, CVD_OPERATOR, Loan<PATTERN_CHECK>>(),
                        g::seq(
                            g::send::<SENSOR, CVD_OPERATOR, Loan<MONITOR_INPUT>>(),
                            g::seq(
                                g::send::<MEASURE_FILES, MEASURER, Loan<MEASURE_FILE>>(),
                                g::send::<CONTROL_FILES, CVD_OPERATOR, Loan<CONTROL_FILE>>(),
                            ),
                        ),
                    ),
                ),
            ),
        ),
    );
    // The actual wafer view follows RIE44, whose local receives distinguish
    // PatternLoaded from PatternFailed. This is a real Endpoint handoff.
    let pattern = g::seq(
        pattern,
        g::send::<ETCH_OPERATOR, RIE, Loan<PATTERN_WAFER>>(),
    );
    g::seq(
        g::send::<DEP_FILES, CVD_OPERATOR, Loan<CVD_STAGE>>(),
        g::seq(photo, g::seq(dep, pattern)),
    )
}

fn fabrication_notices<const INLET: u8, const LABEL: u8>(
    disposition: impl Projectable,
    closed: impl Projectable + Copy,
) -> impl Projectable {
    let publication = g::seq(
        g::send::<INLET, METROLOGY, ReadFabricationValidation<LABEL>>(),
        g::send::<METROLOGY, INLET, FabricationValidation<LABEL>>(),
    );
    g::route(
        g::seq(g::route(publication, disposition).roll(), closed),
        closed,
    )
}

// The actual E producer242/190 is part of shared_service. These real reads are
// joined with that producer before its public190 is sent by DATA80.
fn requested_exposure_reads() -> impl Projectable + Copy {
    let read = g::seq(
        g::send::<LITHO_INBOX, EXPOSURE_RESULT_DATA, ReadExposed>(),
        g::send::<EXPOSURE_RESULT_DATA, LITHO_INBOX, Exposed>(),
    );
    let close = g::send::<LITHO_INBOX, EXPOSURE_RESULT_DATA, PublishedReaderClosed>();
    g::route(g::seq(read.roll(), close), close)
}
fn metadata_closed<const FILE: u8, const DATA: u8>() -> impl Projectable + Copy {
    let closed = g::send::<FILE, DATA, FileExit>();
    g::route(g::seq(file_metadata::<FILE, DATA>().roll(), closed), closed)
}

fn film_input_done() -> impl Projectable + Copy {
    g::seq(
        g::send::<FILM_MEASURE_FILE, METROLOGY, FilmDone>(),
        g::send::<FILM_MEASURE_FILE, FILM_GROWTH_DATA, FilmGrowthClosed>(),
    )
}

fn independent_film_readers() -> impl Projectable + Copy {
    let read = g::seq(
        g::send::<FILM_MEASURE_FILE, METROLOGY, ReadFilmReading>(),
        g::send::<METROLOGY, FILM_RESULT_DATA, ReadFilmReading>(),
    );
    let reply = g::seq(
        g::send::<FILM_RESULT_DATA, METROLOGY, Reading<THICKNESS>>(),
        g::send::<METROLOGY, FILM_MEASURE_FILE, Reading<THICKNESS>>(),
    );
    let done = g::seq(
        g::send::<FILM_MEASURE_FILE, METROLOGY, FilmReaderClosed>(),
        g::send::<METROLOGY, FILM_RESULT_DATA, FilmReaderClosed>(),
    );
    g::route(g::seq(g::seq(read, reply).roll(), done), done)
}

fn pattern_measurement_stream() -> impl Projectable + Copy {
    // Work visits are in the same source choice as whole P. This operand is
    // the genuine zero-work close and contains no fabricated permission.
    g::seq(
        g::send::<PATTERN_READY_FILE, PHOTO_FINISH_DATA, PatternReadyClosed>(),
        g::seq(
            g::send::<PHOTO_FINISH_DATA, MEASURE_FILE, PatternReadyEof>(),
            g::seq(
                g::send::<PHOTO_FINISH_DATA, MEASURE_FILE, PatternReadyClosed>(),
                g::send::<MEASURE_FILE, METROLOGY, PatternMeasurementsClosed>(),
            ),
        ),
    )
}

fn independent_measurement_results() -> impl Projectable + Copy {
    let actual_result = g::send::<FILM_RESULT_PRODUCER, FILM_RESULT_DATA, MeasurementCompletion>();
    let report = g::send::<FILM_MEASURE_FILE, METROLOGY, RequestFilmReport>();
    let eof = g::seq(
        g::send::<FILM_RESULT_PRODUCER, FILM_RESULT_DATA, FilmResultClosed>(),
        g::send::<FILM_RESULT_DATA, METROLOGY, FilmResultClosed>(),
    );
    let reported = g::route(g::seq(report.roll(), eof), eof);
    g::route(g::seq(actual_result.roll(), reported), eof)
}

// Whole literal123 lifetimes: uncompiled/unadopted. Preserve prior rejections.
// Uses the separately pending general zero-minimum roll semantics.
fn exposure_prefix_after_head114() -> impl Projectable + Copy {
    g::seq(
        g::send::<STAGE, STEPPER, SensorPermit<{ Expose::LOGICAL_LABEL }>>(),
        g::seq(
            g::send::<STEPPER, DOSE_MONITOR, Loan<STAGE>>(),
            g::par(
                g::send::<STEPPER, EXPOSURE_RESULT_DATA, ExposurePublication>(),
                g::seq(
                    g::send::<DOSE_RESULT_FILE, STAGE, MonitorRequest<EXPOSURE_DOSE>>(),
                    g::send::<STAGE, MONITOR_INPUT, MonitorRequest<EXPOSURE_DOSE>>(),
                ),
            ),
        ),
    )
}

fn exposure_through_dose_after_head114() -> impl Projectable + Copy {
    let dose = g::seq(
        g::send::<DOSE_RESULT_FILE, STAGE, MonitorRequest<EXPOSURE_DOSE>>(),
        g::seq(
            g::send::<STAGE, MONITOR_INPUT, MonitorRequest<EXPOSURE_DOSE>>(),
            g::seq(
                g::send::<MONITOR_INPUT, STAGE, DoseCompletion>(),
                g::send::<MONITOR_INPUT, DOSE_RESULT_DATA, MonitorReading<EXPOSURE_DOSE>>(),
            ),
        ),
    );
    let passed = g::send::<STAGE, STEPPER, DosePassed>();
    let failed = g::seq(g::send::<STAGE, STEPPER, DoseFailed>(), dose);
    let ready = g::seq(
        g::seq(
            g::send::<MONITOR_INPUT, STAGE, DoseCompletion>(),
            g::send::<MONITOR_INPUT, DOSE_RESULT_DATA, MonitorReading<EXPOSURE_DOSE>>(),
        ),
        g::route(passed, g::seq(failed.roll(), passed)),
    );
    g::seq(exposure_prefix_after_head114(), ready)
}

fn exposure_through_dose114() -> impl Projectable + Copy {
    g::seq(
        exposure_through_dose_after_head114(),
        g::send::<DOSE_MONITOR, STEPPER, Loan<STAGE>>(),
    )
}

fn endpoint_inspection_head114() -> impl Projectable + Copy {
    g::seq(
        g::send::<PATTERN_CHECK, PATTERN_WAFER, MonitorRequest<ETCH_ENDPOINT>>(),
        g::seq(
            g::send::<PATTERN_WAFER, MONITOR_INPUT, MonitorRequest<ETCH_ENDPOINT>>(),
            g::send::<MONITOR_INPUT, PATTERN_WAFER, MonitorReading<ETCH_ENDPOINT>>(),
        ),
    )
}

fn endpoint_inspection_pass114() -> impl Projectable + Copy {
    g::seq(
        g::send::<PATTERN_WAFER, MONITOR_INPUT, EndpointPassed>(),
        g::par(
            g::send::<MONITOR_INPUT, PATTERN_CHECK, MonitorReading<ETCH_ENDPOINT>>(),
            g::seq(
                g::send::<MONITOR, PHOTO_FINISH_DATA, ClearedPattern>(),
                g::seq(
                    g::send::<MONITOR, ETCH_POWER, MountedWafer<PATTERN_WAFER>>(),
                    g::send::<ETCH_POWER, RIE, MountedWafer<PATTERN_WAFER>>(),
                ),
            ),
        ),
    )
}

fn endpoint_inspection_recheck114() -> impl Projectable + Copy {
    g::seq(
        g::send::<PATTERN_WAFER, MONITOR_INPUT, EndpointFailed>(),
        g::seq(
            g::send::<MONITOR_INPUT, PATTERN_CHECK, MonitorReading<ETCH_ENDPOINT>>(),
            endpoint_inspection_head114(),
        ),
    )
}

fn endpoint_inspection_reply114() -> impl Projectable + Copy {
    let passed = endpoint_inspection_pass114();
    g::route(
        passed,
        g::seq(endpoint_inspection_recheck114().roll(), passed),
    )
}

fn endpoint_inspection114() -> impl Projectable + Copy {
    g::seq(
        endpoint_inspection_head114(),
        endpoint_inspection_reply114(),
    )
}

fn pattern_outcome_bare114() -> impl Projectable + Copy {
    let passed = g::seq(
        g::send::<RIE, PLASMA_INPUT, PatternLoaded>(),
        g::seq(
            g::send::<RIE, ETCH_POWER, MountedWafer<PATTERN_WAFER>>(),
            g::seq(
                g::send::<ETCH_POWER, MONITOR, MountedWafer<PATTERN_WAFER>>(),
                endpoint_inspection114(),
            ),
        ),
    );
    let failed = g::seq(
        g::send::<RIE, PLASMA_INPUT, PatternFailed>(),
        g::seq(
            g::send::<RIE, ETCH_POWER, PatternFailed>(),
            g::seq(
                g::send::<ETCH_POWER, MONITOR, PatternFailed>(),
                g::send::<MONITOR, PHOTO_FINISH_DATA, PatternFailed>(),
            ),
        ),
    );
    g::route(passed, failed)
}

// Instrument-custody candidate. Actual45 is the etch-instrument authority.
// A real P request withdraws it to the monitor's physical owner before the
// actual P permit/effect. It is returned after the actual46 cycle (or failure).
// Profile forwards the one actual guest payload through45 and8, retaining
// the existing two-resource physical-effect contract and one fd write.

fn alignment_custody124() -> impl Projectable + Copy {
    g::seq(
        g::send::<CVD_OPERATOR, DOSE_MONITOR, Loan<STEPPER>>(),
        g::seq(
            g::send::<CVD_OPERATOR, DOSE_MONITOR, Loan<STAGE>>(),
            g::seq(
                g::send::<STAGE, DOSE_MONITOR, SensorPermit<DEPOSITOR_ALIGNMENT>>(),
                g::seq(
                    g::send::<DOSE_MONITOR, CVD_OPERATOR, Loan<STAGE>>(),
                    g::seq(
                        g::send::<DOSE_MONITOR, CVD_OPERATOR, Loan<STEPPER>>(),
                        g::seq(
                            g::send::<DOSE_MONITOR, ALIGNMENT_DATA, AlignmentReading>(),
                            g::route(
                                g::send::<DOSE_MONITOR, CVD_STAGE, AlignmentPassed>(),
                                g::send::<DOSE_MONITOR, CVD_STAGE, AlignmentFailed>(),
                            ),
                        ),
                    ),
                ),
            ),
        ),
    )
}

fn actual_alignment_with_current_exposure132() -> impl Projectable + Copy {
    let aligned = g::seq(actual_alignment_request_head(), alignment_custody124());
    g::route(aligned, aligned).resolve::<ACTUAL_CURRENT_EXPOSURE_FOR_ALIGNMENT132>()
}

fn profile_instrument_request45() -> impl Projectable + Copy {
    g::seq(
        g::send::<PROFILE_RESULT_FILE, ETCH_POWER, Profile>(),
        g::send::<ETCH_POWER, RIE, ChamberPermit<ETCH_PROFILE>>(),
    )
}

// Each original physical Profile publishes exactly one real result.
// Its publication belongs to that same B invocation, not an unrelated roll.
fn profile_with_instrument45() -> impl Projectable + Copy {
    let passed = g::seq(
        g::send::<RIE, STAGE, ProfilePassed>(),
        g::send::<RIE, ETCH_POWER, ProfilePassed>(),
    );
    let failed = g::seq(
        g::send::<RIE, STAGE, ProfileFailed>(),
        g::seq(
            g::send::<RIE, ETCH_POWER, ProfileFailed>(),
            g::seq(
                g::send::<RIE, PROFILE_RESULT_DATA, ProfileReading>(),
                g::seq(
                    profile_instrument_request45(),
                    g::send::<ETCH_POWER, STAGE, Profile>(),
                ),
            ),
        ),
    );
    let material = g::seq(
        g::send::<RIE, DOSE_MONITOR, ProfileCompletion>(),
        g::par(
            g::send::<RIE, PROFILE_RESULT_DATA, ProfileReading>(),
            g::seq(
                g::send::<DOSE_MONITOR, STEPPER, ProfileCompletion>(),
                g::seq(
                    g::send::<STEPPER, DOSE_MONITOR, ExposureCompletion>(),
                    g::seq(
                        g::send::<DOSE_MONITOR, RIE, ExposureCompletion>(),
                        g::send::<RIE, STEPPER, Loan<STAGE>>(),
                    ),
                ),
            ),
        ),
    );
    g::seq(
        profile_instrument_request45(),
        g::seq(
            g::send::<STEPPER, RIE, Loan<STAGE>>(),
            g::seq(
                g::send::<ETCH_POWER, STAGE, Profile>(),
                g::seq(g::route(passed, g::seq(failed.roll(), passed)), material),
            ),
        ),
    )
}

fn pattern_with_instrument45() -> impl Projectable + Copy {
    let request = g::send::<PHOTO_FINISH_FILE, RIE, PatternEtch>();
    let input = g::seq(
        g::route(request, request).resolve::<ACTUAL_CURRENT_EXPOSURE_FOR_PATTERN1534>(),
        g::seq(
            g::send::<CVD_OPERATOR, MONITOR, Loan<ETCH_POWER>>(),
            g::seq(
                g::send::<RIE, PLASMA_INPUT, PatternEtch>(),
                g::seq(
                    g::send::<RIE, ETCH_POWER, PatternEtch>(),
                    g::send::<ETCH_POWER, RIE, ChamberPermit<PATTERN_ETCH>>(),
                ),
            ),
        ),
    );
    g::seq(
        input,
        g::seq(
            pattern_outcome_bare114(),
            g::send::<MONITOR, CVD_OPERATOR, Loan<ETCH_POWER>>(),
        ),
    )
}

// Isolated pure-source fragments for root's whole15m/medium.rs integration.
// Not a complete global and not compiled/adopted. No nullable constructor is
// invented here: the three prefix arguments below must eventually be formed
// by the separately reviewed general source semantics.
//
// Reuse the checked declarations in cohort_power45_checked_p.rs and
// power45-pattern-compact.rs. The latter's actual83 -> 46 reading/87-or88
// protocol matches the direct body; source77's older private outcome split
// must not be substituted for it.

fn whole_stage_and_validation_visit45(
    validation_visit: impl Projectable + Copy,
) -> impl Projectable + Copy {
    let exposure = g::seq(
        g::send::<LITHO_INBOX, STEPPER, Expose>(),
        exposure_through_dose114(),
    );
    let exposure_or_profile = g::route(profile_with_instrument45(), exposure).resolve::<1532>();
    // All actual8 transfers are in this one prefix body. No65 use occurs.
    g::route(exposure_or_profile, validation_visit)
}

fn whole_post_rate45() -> impl Projectable + Copy {
    let alignment = actual_alignment_with_current_exposure132();
    let exit = actual_midload_exit();
    // The actual Rate result still decides A versus a recoverable Exit.
    g::route(g::route(alignment, exit), exit).resolve::<ACTUAL_RATE_RESULT>()
}

fn whole_load_without_stage_copies45() -> impl Projectable + Copy {
    let rate = g::seq(
        g::send::<DEP_INBOX, CVD_STAGE, Rate>(),
        g::seq(
            g::send::<PROBE, MONITOR_INPUT, Rate>(),
            g::send::<MONITOR_INPUT, PROBE, SensorPermit<DEPOSITION_RATE>>(),
        ),
    );
    let outcome = g::seq(
        g::route(
            g::send::<PROBE, MONITOR_INPUT, RatePassed>(),
            g::send::<PROBE, MONITOR_INPUT, RateFailed>(),
        ),
        g::send::<CVD_STAGE, DEP_INBOX, RateResult>(),
    );
    g::seq(
        g::send::<DEP_INBOX, CVD_STAGE, Growth>(),
        g::par(
            g::send::<CVD_STAGE, GROWN_DATA, GrowthCompletion>(),
            g::route(
                g::seq(g::seq(rate, outcome).roll(), whole_post_rate45()),
                actual_midload_exit(),
            ),
        ),
    )
}

fn whole_alignment_retry_without_stage_copies45() -> impl Projectable + Copy {
    let rate = g::seq(
        g::send::<DEP_INBOX, CVD_STAGE, Rate>(),
        g::seq(
            g::send::<PROBE, MONITOR_INPUT, Rate>(),
            g::send::<MONITOR_INPUT, PROBE, SensorPermit<DEPOSITION_RATE>>(),
        ),
    );
    let outcome = g::seq(
        g::route(
            g::send::<PROBE, MONITOR_INPUT, RatePassed>(),
            g::send::<PROBE, MONITOR_INPUT, RateFailed>(),
        ),
        g::send::<CVD_STAGE, DEP_INBOX, RateResult>(),
    );
    let resampled = g::seq(g::seq(rate, outcome).roll(), whole_post_rate45());
    g::route(resampled, actual_alignment_with_current_exposure132())
}

fn whole_film_input_without_stage_copies45() -> impl Projectable + Copy {
    let load = whole_load_without_stage_copies45();
    let retry = whole_alignment_retry_without_stage_copies45();
    let thickness = g::send::<FILM_MEASURE_FILE, METROLOGY, Dimension<THICKNESS>>();
    g::route(
        g::route(load, thickness),
        g::route(load, retry).resolve::<ACTUAL_LOAD_CONTINUATION>(),
    )
    .resolve::<ACTUAL_FILM_MATERIAL>()
}

fn whole_photo_lifetime45() -> impl Projectable + Copy {
    let visit = g::route(pattern_with_instrument45(), guarded_pattern_ready());
    let closed = g::seq(
        g::send::<PHOTO_FINISH_FILE, RIE, PatternInputClosed>(),
        pattern_material_closed(),
    );
    let input = g::route(g::seq(visit.roll(), closed), closed);
    let read = g::seq(
        g::send::<PHOTO_FINISH_FILE, PLASMA_INPUT, ReadPattern>(),
        g::send::<PLASMA_INPUT, PHOTO_FINISH_FILE, PatternResult>(),
    );
    let io = g::route(
        read,
        file_metadata::<PHOTO_FINISH_FILE, PHOTO_FINISH_DATA>(),
    );
    let public_closed = g::seq(
        g::send::<PHOTO_FINISH_FILE, PHOTO_FINISH_DATA, FileExit>(),
        g::send::<PHOTO_FINISH_FILE, PLASMA_INPUT, PublishedReaderClosed>(),
    );
    let public = g::route(g::seq(io.roll(), public_closed), public_closed);
    g::seq(
        g::par(input, public),
        g::seq(
            g::send::<PLASMA_INPUT, LITHO_FILES, Loan<PHOTO_FINISH_FILE>>(),
            g::send::<PLASMA_INPUT, PHOTO_FINISH_FILE, PatternResultClosed>(),
        ),
    )
}

fn whole_etcher_closed45() -> impl Projectable + Copy {
    g::seq(
        g::send::<ETCH_INBOX, RIE, EtcherClosed>(),
        g::par(
            g::par(
                g::send::<RIE, CVD_STAGE, EtcherStressClosed>(),
                g::send::<RIE, ETCH_CALIBRATION_FILE, EtcherClosed>(),
            ),
            g::par(
                g::send::<RIE, MONITOR_INPUT, EtcherMonitoringClosed>(),
                g::par(
                    // Actual operator67 receives the same service EOF bytes.
                    g::send::<RIE, CVD_OPERATOR, EtcherPowerClosed>(),
                    g::seq(
                        g::send::<RIE, METROLOGY, EtchReleaseClosed>(),
                        g::send::<METROLOGY, ETCH_MEASURE_FILE, EtchNoticeClosed>(),
                    ),
                ),
            ),
        ),
    )
}

fn whole_reference_checks_closed45() -> impl Projectable + Copy {
    g::seq(
        g::seq(
            g::send::<WAFER, METROLOGY, ReferenceChecksClosed>(),
            g::send::<WAFER, CVD_STAGE, ReferenceChecksClosed>(),
        ),
        g::seq(
            g::send::<WAFER, RIE, ReferenceChecksClosed>(),
            g::send::<RIE, CVD_OPERATOR, ReferenceChecksClosed>(),
        ),
    )
}

// Uncompiled source draft. allow_empty is the pending general source operation.
// This file is not a replacement for the canonical global until constructor,
// original-future cuts and whole application validation pass.

fn dep14_work_prefix119() -> impl Projectable + Copy {
    let notices = g::route(
        g::seq(
            g::send::<DEP_INBOX, METROLOGY, ReadFabricationValidation<CONFIRM_DEP>>(),
            g::send::<METROLOGY, DEP_INBOX, FabricationValidation<CONFIRM_DEP>>(),
        ),
        g::seq(
            g::send::<DEP_INBOX, METROLOGY, ReadDisposition<DEP_DISPOSITION>>(),
            g::send::<METROLOGY, DEP_INBOX, LotDisposition<DEP_DISPOSITION>>(),
        ),
    );
    let grown_reads = g::seq(
        g::send::<DEP_INBOX, GROWN_DATA, ReadGrown>(),
        g::send::<GROWN_DATA, DEP_INBOX, Grown>(),
    );
    let alignment_reads = g::seq(
        g::send::<DEP_INBOX, ALIGNMENT_DATA, ReadAlignmentResult>(),
        g::send::<ALIGNMENT_DATA, DEP_INBOX, AlignmentReading>(),
    );
    g::par(
        whole_film_input_without_stage_copies45()
            .roll()
            .allow_empty(),
        g::par(
            file_metadata::<DEP_INBOX, DEP_FILES>().roll().allow_empty(),
            g::par(
                notices.roll().allow_empty(),
                g::par(
                    grown_reads.roll().allow_empty(),
                    alignment_reads.roll().allow_empty(),
                ),
            ),
        ),
    )
}

fn dep14_control_closed119() -> impl Projectable + Copy {
    // This is the actual order emitted by the existing DEP guest shutdown.
    // The first154 is an actual EOF alternative to F, not a future-F resolver.
    // The received-i32 case is explicit here. The right branch contains no
    // second Exit or244.
    // The active partial-G / first154 selection timing remains a separate cut.
    let end = g::route(
        g::seq(
            g::send::<DEP_INBOX, CVD_STAGE, Exit>(),
            g::seq(actual_probe_input_closed(), actual_alignment_input_closed()),
        ),
        actual_alignment_input_closed(),
    )
    .resolve::<ACTUAL_DEPOSITION_EXIT>();
    g::seq(
        g::send::<DEP_INBOX, METROLOGY, ValidationReadClosed<DEP_VALIDATION_EXIT>>(),
        g::seq(
            g::send::<DEP_INBOX, DEP_FILES, FileExit>(),
            g::seq(
                g::send::<DEP_INBOX, GROWN_DATA, GrownReaderClosed>(),
                g::seq(
                    g::send::<DEP_INBOX, ALIGNMENT_DATA, AlignmentReaderClosed>(),
                    end,
                ),
            ),
        ),
    )
}

fn dep14_results_and_return119() -> impl Projectable + Copy {
    let producer_eofs = g::par(
        g::send::<CVD_STAGE, GROWN_DATA, GrownClosed>(),
        g::send::<DOSE_MONITOR, ALIGNMENT_DATA, AlignmentProducerClosed>(),
    );
    let public_eofs = g::par(
        g::send::<GROWN_DATA, DEP_INBOX, GrownClosed>(),
        g::seq(
            g::send::<CVD_STAGE, ALIGNMENT_DATA, AlignmentResultClosed>(),
            g::send::<ALIGNMENT_DATA, DEP_INBOX, AlignmentResultClosed>(),
        ),
    );
    g::seq(
        g::send::<CVD_OPERATOR, DEP_FILES, Loan<DEP_INBOX>>(),
        g::seq(producer_eofs, public_eofs),
    )
}

fn released_film_consumer119() -> impl Projectable + Copy {
    let read = g::send::<FILM_GROWTH_DATA, GROWN_DATA, MaterialRead>();
    let reply = g::route(
        g::send::<GROWN_DATA, FILM_GROWTH_DATA, GrowthMaterial>(),
        g::send::<GROWN_DATA, FILM_GROWTH_DATA, GrowthMaterialClosed>(),
    );
    let closed = g::send::<FILM_GROWTH_DATA, GROWN_DATA, FilmGrowthClosed>();
    let material = g::route(g::seq(g::seq(read, reply).roll(), closed), closed);
    g::seq(
        g::send::<FILM_GROWTH_DATA, METROLOGY, AlignmentPassed>(),
        g::seq(
            g::send::<METROLOGY, FILM_MEASURE_FILE, FilmNotice>(),
            g::par(material, film_input_done()),
        ),
    )
}

fn unreleased_film_consumer119() -> impl Projectable + Copy {
    g::seq(
        g::send::<CVD_STAGE, FILM_GROWTH_DATA, FilmUnreleased>(),
        g::seq(
            g::send::<FILM_GROWTH_DATA, METROLOGY, FilmUnreleased>(),
            g::seq(
                g::send::<METROLOGY, FILM_MEASURE_FILE, FilmNotice>(),
                g::par(
                    g::seq(
                        film_input_done(),
                        g::send::<FILM_GROWTH_DATA, GROWN_DATA, FilmGrowthClosed>(),
                    ),
                    g::send::<CVD_STAGE, FILM_MEASURE_FILE, FilmClosed>(),
                ),
            ),
        ),
    )
}

fn dep14_and_film_lifetime123(
    stepper_input_closed: impl Projectable + Copy,
) -> impl Projectable + Copy {
    let first_f = g::seq(
        g::send::<DEP_INBOX, CVD_STAGE, ReleaseFilm>(),
        g::send::<CVD_STAGE, FILM_GROWTH_DATA, AlignmentPassed>(),
    );
    let released = g::seq(
        first_f,
        g::par(
            g::seq(
                dep14_control_closed119(),
                g::par(
                    dep14_results_and_return119(),
                    g::send::<CVD_STAGE, FILM_MEASURE_FILE, FilmClosed>(),
                ),
            ),
            released_film_consumer119(),
        ),
    );
    let no_f = g::seq(
        dep14_control_closed119(),
        g::par(dep14_results_and_return119(), unreleased_film_consumer119()),
    );
    let finish = g::route(g::route(released, no_f), no_f).resolve::<ACTUAL_ALIGNMENT_RESULT>();
    // Only the work prefix transfers actual6/8. Its real closure inputs use6
    // after that prefix, alongside actual14 result/return and film completion.
    // Do not place these6 operations in a sibling of the transferring prefix.
    g::seq(dep14_work_prefix119(), g::par(finish, stepper_input_closed))
}

// An actual first FileExit is sufficient when the guest never touched its
// mounted file. The existing private shell I/O operand is unchanged.
fn whole_recipient_io120<const VM: u8, const INBOX: u8, const DATA: u8, const TERM: u8>()
-> impl Projectable + Copy {
    g::par(
        metadata_closed::<INBOX, DATA>(),
        g::seq(private_io::<VM, TERM>(), g::send::<VM, TERM, Exit>()),
    )
}

fn source() -> impl Projectable {
    let load_etch = g::seq(
        g::send::<ETCH_INBOX, RIE, ReactiveEtch>(),
        g::seq(
            g::send::<RIE, ETCH_POWER, ReactiveEtch>(),
            g::send::<ETCH_POWER, RIE, ChamberPermit<REACTIVE_ION_ETCH>>(),
        ),
    );
    let etch_reply = g::send::<ETCH_RESIDENT, ETCH_INBOX, EtchResult>();
    let loaded_etch = g::seq(
        g::send::<RIE, ETCH_POWER, EtchLoaded>(),
        g::seq(
            etch_reply,
            g::send::<RIE, ETCH_POWER, EtchResidentTransfer>(),
        ),
    );
    let etch_rate = g::seq(
        g::send::<ETCH_CALIBRATION_FILE, ETCH_RESIDENT, MonitorRequest<ETCH_RATE>>(),
        g::seq(
            g::send::<ETCH_RESIDENT, MONITOR_INPUT, MonitorRequest<ETCH_RATE>>(),
            g::send::<MONITOR_INPUT, ETCH_RESIDENT, MonitorReading<ETCH_RATE>>(),
        ),
    );
    let rate_reply = g::send::<MONITOR_INPUT, ETCH_CALIBRATION_FILE, MonitorReading<ETCH_RATE>>();
    let passed_etch_rate = g::seq(
        g::send::<ETCH_RESIDENT, MONITOR_INPUT, EtchRatePassed>(),
        rate_reply,
    );
    let retry_etch_rate = g::seq(
        g::send::<ETCH_RESIDENT, MONITOR_INPUT, EtchRateFailed>(),
        g::seq(rate_reply, etch_rate),
    );
    let stress = g::seq(
        g::send::<ETCH_CALIBRATION_FILE, ETCH_RESIDENT, Stress>(),
        g::seq(
            g::send::<ETCH_RESIDENT, CVD_STAGE, Stress>(),
            g::send::<CVD_STAGE, ETCH_RESIDENT, ChamberPermit<FILM_STRESS>>(),
        ),
    );
    let stress_reply = g::send::<ETCH_RESIDENT, ETCH_CALIBRATION_FILE, StressReading>();
    let passed_stress = g::seq(
        g::send::<ETCH_RESIDENT, CVD_STAGE, StressPassed>(),
        g::seq(
            g::seq(
                g::send::<ETCH_RESIDENT, METROLOGY, EtchCalibrated>(),
                stress_reply,
            ),
            g::send::<ETCH_POWER, RIE, EtchResidentTransfer>(),
        ),
    );
    let retry_stress = g::seq(
        g::send::<ETCH_RESIDENT, CVD_STAGE, StressFailed>(),
        g::seq(stress_reply, stress),
    );
    let etch_calibration = g::seq(
        g::seq(
            etch_rate,
            g::route(
                passed_etch_rate,
                g::seq(retry_etch_rate.roll(), passed_etch_rate),
            ),
        ),
        g::seq(
            stress,
            g::route(passed_stress, g::seq(retry_stress.roll(), passed_stress)),
        ),
    );
    let failed_etch = g::seq(g::send::<RIE, ETCH_POWER, EtchFailed>(), etch_reply);
    let reactive_etch = g::seq(
        load_etch,
        g::route(g::seq(loaded_etch, etch_calibration), failed_etch),
    );
    let measure_profile = g::seq(
        g::send::<ETCH_MEASURE_FILE, METROLOGY, Dimension<PROFILE>>(),
        g::send::<METROLOGY, ETCH_MEASURE_FILE, Reading<PROFILE>>(),
    );
    let report_profile = g::send::<ETCH_MEASURE_FILE, METROLOGY, RequestProfileReport>();
    let measurement_closed = g::send::<ETCH_MEASURE_FILE, METROLOGY, EtchMeasurementsClosed>();
    let close_profile = g::route(
        g::seq(report_profile.roll(), measurement_closed),
        measurement_closed,
    );
    let measure_etch = g::route(
        g::seq(measure_profile.roll(), close_profile),
        measurement_closed,
    );
    let etcher_closed = whole_etcher_closed45();
    // Producer closure does not acknowledge that the reader consumed Notice.
    // Keep Notice before measurement; the final join still drains both arms.
    let etch_ready = g::seq(
        g::send::<ETCH_INBOX, METROLOGY, ReleaseEtch>(),
        g::par(
            g::seq(
                g::send::<METROLOGY, ETCH_MEASURE_FILE, EtchNotice>(),
                measure_etch,
            ),
            etcher_closed,
        ),
    );
    let etch_not_released = g::seq(etcher_closed, measurement_closed);
    // Actual load outcome decides whether a real ReleaseEtch is available.
    // Its first request/EOF still comes from the guest, not a future prediction.
    let etcher_finish = g::route(g::route(etch_ready, etch_not_released), etch_not_released)
        .resolve::<ACTUAL_ETCH_LOAD_RESULT>();
    let etcher_file_exit = g::send::<ETCH_INBOX, ETCH_FILES, FileExit>();
    let calibration_exit = g::send::<ETCH_CALIBRATION_FILE, ETCH_CALIBRATION_DATA, FileExit>();
    let calibration_io = g::route(
        g::seq(
            file_metadata::<ETCH_CALIBRATION_FILE, ETCH_CALIBRATION_DATA>().roll(),
            calibration_exit,
        ),
        calibration_exit,
    );
    let etcher_io = g::par(
        g::route(
            g::seq(
                file_metadata::<ETCH_INBOX, ETCH_FILES>().roll(),
                etcher_file_exit,
            ),
            etcher_file_exit,
        ),
        g::seq(
            private_io::<ETCH, ETCH_TERM>(),
            g::send::<ETCH, ETCH_TERM, Exit>(),
        ),
    );
    let etch_measure_file_exit = g::send::<ETCH_MEASURE_FILE, ETCH_MEASURE_FILES, FileExit>();
    let etch_measure_io = g::route(
        g::seq(
            file_metadata::<ETCH_MEASURE_FILE, ETCH_MEASURE_FILES>().roll(),
            etch_measure_file_exit,
        ),
        etch_measure_file_exit,
    );
    let read_film_report = g::seq(
        g::send::<CONTROL_FILE, METROLOGY, ReadFilmReport>(),
        g::send::<METROLOGY, CONTROL_FILE, FilmReport>(),
    );
    let read_etch_report = g::seq(
        g::send::<CONTROL_FILE, METROLOGY, ReadEtchReport>(),
        g::send::<METROLOGY, CONTROL_FILE, EtchProfileReport>(),
    );
    let validation = g::seq(
        g::send::<CONTROL_FILE, METROLOGY, CrossReference>(),
        g::seq(
            g::route(
                g::send::<METROLOGY, MONITOR_INPUT, CrossReference>(),
                g::send::<METROLOGY, MONITOR_INPUT, CrossReferenceFailed>(),
            ),
            g::seq(
                g::send::<MONITOR_INPUT, METROLOGY, CrossReferenceResult>(),
                g::send::<METROLOGY, CONTROL_FILE, CrossReferenceResult>(),
            ),
        ),
    );
    let finish_validation = g::seq(
        g::send::<CONTROL_FILE, METROLOGY, ValidationExit>(),
        g::send::<METROLOGY, PUBLISHER, ValidationPublicationsClosed>(),
    );
    let stop_cross_reference = g::seq(
        g::send::<CONTROL_FILE, METROLOGY, CrossReferenceExit>(),
        g::send::<METROLOGY, MONITOR_INPUT, ValidationClosed>(),
    );
    let validating = g::route(
        g::seq(validation.roll(), stop_cross_reference),
        stop_cross_reference,
    );
    let stop_reading = g::send::<CONTROL_FILE, METROLOGY, Exit>();
    let reports = g::route(
        g::seq(
            g::route(read_film_report, read_etch_report).roll(),
            stop_reading,
        ),
        stop_reading,
    );
    let exit_integration = g::send::<WAFER, METROLOGY, IntegrationExit>();
    let read_validation = g::seq(
        g::send::<WAFER, METROLOGY, ReadValidation>(),
        g::send::<METROLOGY, WAFER, Validated>(),
    );
    let publish_disposition = g::seq(
        g::send::<WAFER, METROLOGY, PublishDisposition>(),
        g::send::<METROLOGY, WAFER, DispositionPublished>(),
    );
    let integration_notices = g::route(
        g::seq(
            g::route(read_validation, publish_disposition).roll(),
            exit_integration,
        ),
        exit_integration,
    );
    // DEP14 notices and its actual154 EOF are wholly inside its own lifetime.
    let validation_reads = g::par(
        integration_notices,
        g::par(
            fabrication_notices::<LITHO_INBOX, CONFIRM_LITHO>(
                g::seq(
                    g::send::<LITHO_INBOX, METROLOGY, ReadDisposition<LITHO_DISPOSITION>>(),
                    g::send::<METROLOGY, LITHO_INBOX, LotDisposition<LITHO_DISPOSITION>>(),
                ),
                g::send::<LITHO_INBOX, METROLOGY, ValidationReadClosed<LITHO_VALIDATION_EXIT>>(),
            ),
            fabrication_notices::<ETCH_INBOX, CONFIRM_ETCH>(
                g::seq(
                    g::send::<ETCH_INBOX, METROLOGY, ReadDisposition<ETCH_DISPOSITION>>(),
                    g::send::<METROLOGY, ETCH_INBOX, LotDisposition<ETCH_DISPOSITION>>(),
                ),
                g::send::<ETCH_INBOX, METROLOGY, ValidationReadClosed<ETCH_VALIDATION_EXIT>>(),
            ),
        ),
    );
    let return_stage = g::send::<METROLOGY, STEPPER, Loan<STAGE>>();
    let measure = g::send::<REFERENCE_FILE, METROLOGY, Measure>();
    let measured = g::send::<METROLOGY, REFERENCE_FILE, Measured>();
    let mounted = g::send::<METROLOGY, REFERENCE_FILE, Mounted>();
    let overlay_passed = g::seq(
        g::seq(g::send::<STAGE, STEPPER, OverlayPassed>(), return_stage),
        measured,
    );
    let overlay_retry = g::seq(
        g::send::<STAGE, STEPPER, OverlayFailed>(),
        g::seq(measured, measure),
    );
    let reference_request = g::send::<REFERENCE_FILE, METROLOGY, Mount>();
    let reference_attempt = g::seq(
        g::route(reference_request, reference_request).resolve::<ACTUAL_VALIDATION_PUBLICATION>(),
        g::route(
            g::seq(
                g::send::<METROLOGY, STEPPER, Mount>(),
                g::seq(
                    g::send::<STEPPER, METROLOGY, ReferenceStage>(),
                    g::seq(
                        g::send::<STAGE, METROLOGY, SensorPermit<STEPPER>>(),
                        g::route(
                            g::seq(
                                g::send::<STAGE, STEPPER, ReferenceMounted>(),
                                g::seq(
                                    g::seq(mounted, measure),
                                    g::route(
                                        overlay_passed,
                                        g::seq(overlay_retry.roll(), overlay_passed),
                                    ),
                                ),
                            ),
                            g::seq(
                                g::seq(g::send::<STAGE, STEPPER, ReferenceDenied>(), return_stage),
                                mounted,
                            ),
                        ),
                    ),
                ),
            ),
            g::seq(
                g::send::<METROLOGY, STEPPER, ReferenceValidationRefused>(),
                mounted,
            ),
        ),
    );
    let overlay_closed = g::seq(
        g::send::<REFERENCE_FILE, METROLOGY, OverlayClosed>(),
        g::seq(
            g::send::<METROLOGY, STEPPER, ReferenceClosed>(),
            g::send::<STEPPER, REFERENCE_FILE, ReferenceClosed>(),
        ),
    );
    let cd_closed = g::seq(
        g::send::<FINAL_CD_FILE, METROLOGY, CdClosed>(),
        g::seq(
            g::send::<METROLOGY, STEPPER, CdClosed>(),
            g::send::<STEPPER, FINAL_CD_FILE, CdClosed>(),
        ),
    );
    let thickness_closed = g::seq(
        g::send::<THICKNESS_FILE, METROLOGY, ThicknessClosed>(),
        g::seq(
            g::send::<METROLOGY, STEPPER, ThicknessClosed>(),
            g::send::<STEPPER, THICKNESS_FILE, ThicknessClosed>(),
        ),
    );
    let film_integrity = g::seq(
        g::send::<WAFER, CVD_STAGE, FilmIntegrity>(),
        g::seq(
            g::send::<CVD_STAGE, METROLOGY, FilmIntegrity>(),
            g::seq(
                g::route(
                    g::seq(
                        g::send::<METROLOGY, CVD_STAGE, FilmOverlayReceipt>(),
                        g::send::<METROLOGY, CVD_STAGE, FilmIntegrity>(),
                    ),
                    g::send::<METROLOGY, CVD_STAGE, FilmOverlayMissing>(),
                ),
                g::seq(
                    g::send::<CVD_STAGE, METROLOGY, FilmInspection>(),
                    g::send::<METROLOGY, WAFER, FilmResult>(),
                ),
            ),
        ),
    );
    let uniformity_result = g::seq(
        g::send::<RIE, METROLOGY, EtchInspection>(),
        g::send::<METROLOGY, WAFER, UniformityResult>(),
    );
    let etch_uniformity = g::seq(
        g::send::<WAFER, RIE, Uniformity>(),
        g::seq(
            g::send::<RIE, METROLOGY, Uniformity>(),
            g::seq(
                g::route(
                    g::seq(
                        g::send::<METROLOGY, ETCH_POWER, OverlayReceipt>(),
                        g::seq(
                            g::send::<METROLOGY, ETCH_POWER, Uniformity>(),
                            g::send::<ETCH_POWER, RIE, ChamberPermit<ETCH_CHAMBER>>(),
                        ),
                    ),
                    g::seq(
                        g::send::<METROLOGY, ETCH_POWER, OverlayMissing>(),
                        g::send::<ETCH_POWER, RIE, OverlayMissing>(),
                    ),
                ),
                uniformity_result,
            ),
        ),
    );
    let cd_reading = g::send::<METROLOGY, FINAL_CD_FILE, Reading<FINAL_CD>>();
    let final_cd_request = g::send::<FINAL_CD_FILE, METROLOGY, Dimension<FINAL_CD>>();
    let final_cd = g::seq(
        g::route(final_cd_request, final_cd_request).resolve::<ACTUAL_VALIDATION_PUBLICATION>(),
        g::route(
            g::seq(
                g::send::<METROLOGY, STEPPER, Dimension<FINAL_CD>>(),
                g::seq(
                    g::send::<STEPPER, METROLOGY, CdStage>(),
                    g::seq(
                        g::send::<STAGE, METROLOGY, SensorPermit<FINAL_CD>>(),
                        g::seq(return_stage, cd_reading),
                    ),
                ),
            ),
            g::seq(
                g::send::<METROLOGY, STEPPER, CdValidationRefused>(),
                cd_reading,
            ),
        ),
    );
    let verified = g::send::<METROLOGY, THICKNESS_FILE, Reading<THICKNESS_VERIFICATION>>();
    let datum = g::seq(
        g::send::<THICKNESS_FILE, METROLOGY, Dimension<REFERENCE_DATUM>>(),
        g::send::<STAGE, METROLOGY, SensorPermit<REFERENCE_DATUM>>(),
    );
    let datum_reading = g::send::<METROLOGY, THICKNESS_FILE, Reading<REFERENCE_DATUM>>();
    let datum_passed = g::seq(
        g::seq(g::send::<STAGE, STEPPER, DatumPassed>(), return_stage),
        datum_reading,
    );
    let datum_retry = g::seq(
        g::send::<STAGE, STEPPER, DatumFailed>(),
        g::seq(datum_reading, datum),
    );
    let thickness_request =
        g::send::<THICKNESS_FILE, METROLOGY, Dimension<THICKNESS_VERIFICATION>>();
    let thickness_stage = g::seq(
        g::route(thickness_request, thickness_request).resolve::<ACTUAL_VALIDATION_PUBLICATION>(),
        g::route(
            g::seq(
                g::send::<METROLOGY, STEPPER, Dimension<THICKNESS_VERIFICATION>>(),
                g::seq(
                    g::send::<STEPPER, METROLOGY, ThicknessStage>(),
                    g::seq(
                        g::send::<STAGE, METROLOGY, SensorPermit<THICKNESS_VERIFICATION>>(),
                        g::route(
                            g::seq(
                                g::send::<STAGE, STEPPER, ThicknessReady>(),
                                g::seq(
                                    g::seq(verified, datum),
                                    g::route(
                                        datum_passed,
                                        g::seq(datum_retry.roll(), datum_passed),
                                    ),
                                ),
                            ),
                            g::seq(
                                g::seq(g::send::<STAGE, STEPPER, ThicknessDenied>(), return_stage),
                                verified,
                            ),
                        ),
                    ),
                ),
            ),
            g::seq(
                g::send::<METROLOGY, STEPPER, ThicknessValidationRefused>(),
                verified,
            ),
        ),
    );
    let integration_file_exit = g::send::<WAFER, ALIGNER, FileExit>();
    let integration_io = g::par(
        g::route(
            g::seq(
                file_metadata::<WAFER, ALIGNER>().roll(),
                integration_file_exit,
            ),
            integration_file_exit,
        ),
        g::seq(
            private_io::<ENGINEER, TERMINAL>(),
            g::send::<ENGINEER, TERMINAL, Exit>(),
        ),
    );
    let pattern_file_exit = g::send::<PATTERN_CHECK, PATTERN_FILES, FileExit>();
    let pattern_io = g::route(
        g::seq(
            file_metadata::<PATTERN_CHECK, PATTERN_FILES>().roll(),
            pattern_file_exit,
        ),
        pattern_file_exit,
    );
    let actual_publication = g::seq(
        g::send::<CONTROL_FILE, METROLOGY, Confirmation<ALL_VALIDATED>>(),
        g::seq(
            g::route(
                g::seq(
                    g::send::<METROLOGY, PUBLISHER, ValidationPublished>(),
                    g::send::<PUBLISHER, STEPPER, ValidationPublished>(),
                ),
                g::seq(
                    g::send::<METROLOGY, PUBLISHER, ValidationRefused>(),
                    g::send::<PUBLISHER, STEPPER, ValidationRefused>(),
                ),
            ),
            g::send::<METROLOGY, CONTROL_FILE, PublicationResult>(),
        ),
    );
    let validation_visit = g::route(
        actual_publication,
        g::route(reference_attempt, g::route(final_cd, thickness_stage)),
    );
    let validation_closed = g::par(
        g::seq(
            finish_validation,
            g::send::<PUBLISHER, STEPPER, ValidationPublicationsClosed>(),
        ),
        g::par(overlay_closed, g::par(cd_closed, thickness_closed)),
    );
    // Four independent real body operands. Stage/E/Profile remains live while
    // actual50 Rate/Stress is partial; a next Reactive load retains that body's
    // actual50-return predecessor. The50 carrier remains original45->44.
    let prefixes = g::par(
        whole_stage_and_validation_visit45(validation_visit)
            .roll()
            .allow_empty(),
        g::par(
            reactive_etch.roll().allow_empty(),
            g::par(
                etch_uniformity.roll().allow_empty(),
                film_integrity.roll().allow_empty(),
            ),
        ),
    );
    // Genuine67 continuation fragments, in order: DEP, P, Etch EOF, Reference EOF.
    // The prefix above contains no logical67 operation. No borrowed67 payload
    // or fabricated source-par boundary is introduced by the body.
    let independent_lifetimes = g::par(
        dep14_and_film_lifetime123(g::par(
            g::send::<LITHO_INBOX, STEPPER, Exit>(),
            validation_closed,
        )),
        g::par(
            whole_photo_lifetime45(),
            g::par(etcher_finish, whole_reference_checks_closed45()),
        ),
    );
    let shared_inputs = g::seq(prefixes, independent_lifetimes);
    //14 metadata moved to DEP lifetime;65 metadata moved to photo public lifetime.
    let guest_metadata = g::par(
        pattern_io,
        g::par(
            g::par(
                metadata_closed::<REFERENCE_FILE, REFERENCE_FILE_DATA>(),
                g::par(
                    metadata_closed::<FINAL_CD_FILE, FINAL_CD_FILE_DATA>(),
                    metadata_closed::<THICKNESS_FILE, THICKNESS_FILE_DATA>(),
                ),
            ),
            g::par(
                metadata_closed::<PATTERN_READY_FILE, PATTERN_READY_METADATA>(),
                g::par(
                    metadata_closed::<FILM_MEASURE_FILE, FILM_MEASURE_METADATA>(),
                    g::par(
                        metadata_closed::<DOSE_RESULT_FILE, DOSE_OBJECT_METADATA>(),
                        metadata_closed::<PROFILE_RESULT_FILE, PROFILE_OBJECT_METADATA>(),
                    ),
                ),
            ),
        ),
    );
    let guest_private_io = g::par(
        g::par(
            whole_recipient_io120::<LITHO, LITHO_INBOX, LITHO_FILES, LITHO_TERM>(),
            g::seq(
                private_io::<DEP, DEP_TERM>(),
                g::send::<DEP, DEP_TERM, Exit>(),
            ),
        ),
        g::par(
            g::par(g::par(etcher_io, calibration_io), etch_measure_io),
            g::par(
                whole_recipient_io120::<MEASURER, MEASURE_FILE, MEASURE_FILES, MEASURE_TERM>(),
                g::par(
                    whole_recipient_io120::<CONTROL, CONTROL_FILE, CONTROL_FILES, CONTROL_TERM>(),
                    integration_io,
                ),
            ),
        ),
    );
    // The real public reader EOFs precede source retirement. Their final
    // producer EOF replies remain later, at the actual metadata owner.
    let dose_read = g::seq(
        g::send::<DOSE_RESULT_FILE, DOSE_RESULT_DATA, ReadDose>(),
        g::send::<DOSE_RESULT_DATA, DOSE_RESULT_FILE, MonitorReading<EXPOSURE_DOSE>>(),
    );
    let dose_reader_closed = g::send::<DOSE_RESULT_FILE, DOSE_RESULT_DATA, PublishedReaderClosed>();
    let dose_readers = g::route(
        g::seq(dose_read.roll(), dose_reader_closed),
        dose_reader_closed,
    );
    let profile_read = g::seq(
        g::send::<PROFILE_RESULT_FILE, PROFILE_RESULT_DATA, ReadProfile>(),
        g::send::<PROFILE_RESULT_DATA, PROFILE_RESULT_FILE, ProfileReading>(),
    );
    let profile_reader_closed =
        g::send::<PROFILE_RESULT_FILE, PROFILE_RESULT_DATA, PublishedReaderClosed>();
    let profile_readers = g::route(
        g::seq(profile_read.roll(), profile_reader_closed),
        profile_reader_closed,
    );
    // Every source use of an early-returned head is in this first phase.
    // Real65/14 retirement remains inside its own independent C lifetime.
    // Work's genuine logical67 fragments remain DEP/P/Etch/Reference, width4.
    let shared_head_work = g::par(
        g::par(shared_inputs, validating),
        g::par(
            requested_exposure_reads(),
            g::par(
                g::par(dose_readers, profile_readers),
                g::par(
                    guest_metadata,
                    g::par(
                        guest_private_io,
                        g::par(
                            reports,
                            g::par(validation_reads, pattern_measurement_stream()),
                        ),
                    ),
                ),
            ),
        ),
    );
    // All real73 requests, replies and existing EOFs finish before its actual
    // original67->30 handback. The real publication83 and MET reply futures
    // keep running during this join; no completion flag is introduced.
    let head_work = g::par(
        shared_head_work,
        g::par(
            independent_film_readers(),
            independent_measurement_results(),
        ),
    );
    // Separate genuine source-par frontier. The four work borrows must end
    // before this width9 return phase; do not reuse/extend their fragments.
    let head_returns = g::par(
        g::send::<CVD_OPERATOR, ALIGNER, Loan<WAFER>>(),
        g::par(
            g::send::<CVD_OPERATOR, LITHO_FILES, Loan<LITHO_INBOX>>(),
            g::par(
                g::send::<CVD_OPERATOR, LITHO_FILES, Loan<PROFILE_RESULT_FILE>>(),
                g::par(
                    g::send::<CVD_OPERATOR, ETCH_FILES, Loan<ETCH_INBOX>>(),
                    g::par(
                        g::send::<CVD_OPERATOR, CONTROL_FILES, Loan<CONTROL_FILE>>(),
                        g::par(
                            g::send::<CVD_OPERATOR, REFERENCE_FILE_DATA, Loan<REFERENCE_FILE>>(),
                            g::par(
                                g::send::<CVD_OPERATOR, FINAL_CD_FILE_DATA, Loan<FINAL_CD_FILE>>(),
                                g::par(
                                    g::send::<
                                        CVD_OPERATOR,
                                        THICKNESS_FILE_DATA,
                                        Loan<THICKNESS_FILE>,
                                    >(),
                                    g::send::<CVD_OPERATOR, MEASURE_FILES, Loan<FILM_MEASURE_FILE>>(
                                    ),
                                ),
                            ),
                        ),
                    ),
                ),
            ),
        ),
    );
    let dose_closed = g::seq(
        g::send::<DOSE_MONITOR, MONITOR_INPUT, DoseResultClosed>(),
        g::seq(
            g::send::<MONITOR_INPUT, DOSE_RESULT_DATA, DoseResultClosed>(),
            g::send::<DOSE_RESULT_DATA, DOSE_RESULT_FILE, DoseResultClosed>(),
        ),
    );
    let profile_closed = g::seq(
        g::send::<DOSE_MONITOR, RIE, ProfileResultClosed>(),
        g::seq(
            g::send::<RIE, PROFILE_RESULT_DATA, ProfileResultClosed>(),
            g::send::<PROFILE_RESULT_DATA, PROFILE_RESULT_FILE, ProfileResultClosed>(),
        ),
    );
    let closing = g::seq(
        g::send::<STEPPER, EXPOSURE_RESULT_DATA, ExposureResultClosed>(),
        g::par(
            g::send::<EXPOSURE_RESULT_DATA, LITHO_INBOX, ExposureResultClosed>(),
            g::seq(
                g::send::<STEPPER, DOSE_MONITOR, Exit>(),
                g::par(dose_closed, profile_closed),
            ),
        ),
    );
    // Retire the actual68 first at its metadata owner11, then carry that
    // same file through28 and back to11. The real11->28 receive tells28
    // that67 no longer holds68 before28 withdraws29. Three68 loans remain.
    let ready_head_return = g::seq(
        g::send::<CVD_OPERATOR, LITHO_FILES, Loan<PATTERN_READY_FILE>>(),
        g::seq(
            g::send::<LITHO_FILES, MEASURER, Loan<PATTERN_READY_FILE>>(),
            g::send::<MEASURER, LITHO_FILES, Loan<PATTERN_READY_FILE>>(),
        ),
    );
    let shared_service = g::seq(
        head_work,
        g::seq(
            ready_head_return,
            g::seq(
                g::send::<MEASURER, CVD_OPERATOR, Loan<MEASURE_FILE>>(),
                g::seq(head_returns, closing),
            ),
        ),
    );
    let modes = g::route(
        g::seq(
            g::send::<METER, SENSOR, MonitorRequest<EXPOSURE_DOSE>>(),
            g::send::<SENSOR, METER, SensorPermit<EXPOSURE_DOSE>>(),
        ),
        g::route(
            g::seq(
                g::send::<METER, SENSOR, MonitorRequest<ETCH_ENDPOINT>>(),
                g::send::<SENSOR, METER, SensorPermit<ETCH_ENDPOINT>>(),
            ),
            g::route(
                g::seq(
                    g::send::<METER, SENSOR, MonitorRequest<DEPOSITION_RATE>>(),
                    g::send::<SENSOR, METER, SensorPermit<DEPOSITION_RATE>>(),
                ),
                g::route(
                    g::seq(
                        g::send::<METER, SENSOR, MonitorRequest<ETCH_RATE>>(),
                        g::send::<SENSOR, METER, SensorPermit<ETCH_RATE>>(),
                    ),
                    g::seq(
                        g::send::<METER, SENSOR, CrossReference>(),
                        g::send::<SENSOR, METER, SensorPermit<MONITOR>>(),
                    ),
                ),
            ),
        ),
    );
    let returned_meter = g::send::<MONITOR_INPUT, SENSOR, Loan<METER>>();
    let samples = g::seq(modes, g::send::<METER, SENSOR, SampleResult>());
    let sensor_service = g::route(g::seq(samples.roll(), returned_meter), returned_meter);
    let all_work = g::par(shared_service, sensor_service);
    let extra_bootstrap = g::par(
        g::par(
            g::send::<REFERENCE_FILE_DATA, CVD_OPERATOR, Loan<REFERENCE_FILE>>(),
            g::par(
                g::send::<FINAL_CD_FILE_DATA, CVD_OPERATOR, Loan<FINAL_CD_FILE>>(),
                g::send::<THICKNESS_FILE_DATA, CVD_OPERATOR, Loan<THICKNESS_FILE>>(),
            ),
        ),
        g::par(
            g::par(
                g::send::<ETCH_FILES, CVD_OPERATOR, Loan<ETCH_INBOX>>(),
                g::par(
                    g::send::<ETCH_CALIBRATION_DATA, CVD_OPERATOR, Loan<ETCH_CALIBRATION_FILE>>(),
                    g::send::<ETCH_MEASURE_FILES, CVD_OPERATOR, Loan<ETCH_MEASURE_FILE>>(),
                ),
            ),
            g::par(
                g::send::<ALIGNER, CVD_OPERATOR, Loan<WAFER>>(),
                g::send::<SENSOR, MONITOR_INPUT, Loan<METER>>(),
            ),
        ),
    );
    let data_bootstrap = g::par(
        g::par(
            g::send::<LITHO_FILES, CVD_OPERATOR, Loan<GROWN_DATA>>(),
            g::send::<LITHO_FILES, DOSE_MONITOR, Loan<ALIGNMENT_DATA>>(),
        ),
        g::par(
            g::send::<LITHO_FILES, CVD_OPERATOR, Loan<EXPOSURE_RESULT_DATA>>(),
            g::par(
                g::send::<LITHO_FILES, METROLOGY, Loan<FILM_GROWTH_DATA>>(),
                g::par(
                    g::send::<LITHO_FILES, METROLOGY, Loan<FILM_RESULT_DATA>>(),
                    g::send::<LITHO_FILES, METROLOGY, Loan<FILM_RESULT_PRODUCER>>(),
                ),
            ),
        ),
    );
    let boot = g::seq(
        g::send::<MEASURER, CVD_OPERATOR, Loan<METROLOGY>>(),
        g::seq(
            bootstrap::<CVD_OPERATOR, CVD_OPERATOR>(),
            g::seq(
                g::send::<MEASURE_FILES, CVD_OPERATOR, Loan<FILM_MEASURE_FILE>>(),
                g::par(extra_bootstrap, data_bootstrap),
            ),
        ),
    );
    let film_and_exposure_data_returns = g::par(
        g::par(
            g::send::<CVD_OPERATOR, LITHO_FILES, Loan<GROWN_DATA>>(),
            g::send::<DOSE_MONITOR, LITHO_FILES, Loan<ALIGNMENT_DATA>>(),
        ),
        g::par(
            g::send::<CVD_OPERATOR, LITHO_FILES, Loan<EXPOSURE_RESULT_DATA>>(),
            g::par(
                g::send::<METROLOGY, LITHO_FILES, Loan<FILM_GROWTH_DATA>>(),
                g::par(
                    g::send::<METROLOGY, LITHO_FILES, Loan<FILM_RESULT_DATA>>(),
                    g::send::<METROLOGY, LITHO_FILES, Loan<FILM_RESULT_PRODUCER>>(),
                ),
            ),
        ),
    );
    // Outer heads2/10/18/23/56/57/58/70/73 have already returned before190.
    // Nested Dose69 and Etch calibration62 retain their original later returns.
    let guest_returns = g::send::<CVD_OPERATOR, LITHO_FILES, Loan<DOSE_RESULT_FILE>>();
    let foreign_input_returns = g::par(
        g::send::<CVD_OPERATOR, ETCH_CALIBRATION_DATA, Loan<ETCH_CALIBRATION_FILE>>(),
        g::par(
            g::send::<CVD_OPERATOR, MEASURE_FILES, Loan<MEASURE_FILE>>(),
            g::send::<CVD_OPERATOR, ETCH_MEASURE_FILES, Loan<ETCH_MEASURE_FILE>>(),
        ),
    );
    let guest_returns = g::par(
        guest_returns,
        g::send::<CVD_OPERATOR, PATTERN_FILES, Loan<PATTERN_CHECK>>(),
    );
    let probe_return = g::seq(
        g::send::<CVD_OPERATOR, SENSOR, Loan<PROBE>>(),
        g::send::<SENSOR, LITHO_FILES, Loan<MONITOR>>(),
    );
    let rie_return = g::seq(
        g::send::<CVD_OPERATOR, ETCH_POWER, Loan<RIE>>(),
        g::seq(
            g::send::<CVD_OPERATOR, LITHO_FILES, Loan<PHOTO_FINISH_DATA>>(),
            g::send::<CVD_OPERATOR, ETCH_OPERATOR, Loan<RIE>>(),
        ),
    );
    let monitor_return = g::send::<CVD_OPERATOR, SENSOR, Loan<MONITOR_INPUT>>();
    let data_returns = g::par(
        film_and_exposure_data_returns,
        g::par(
            g::send::<CVD_OPERATOR, LITHO_FILES, Loan<DOSE_RESULT_DATA>>(),
            g::send::<CVD_OPERATOR, LITHO_FILES, Loan<PROFILE_RESULT_DATA>>(),
        ),
    );
    let instrument_returns = g::par(
        g::par(
            g::send::<CVD_OPERATOR, DEP_FILES, Loan<CVD_STAGE>>(),
            g::send::<CVD_OPERATOR, MEASURER, Loan<METROLOGY>>(),
        ),
        g::par(
            g::send::<FAB_FILES, LITHO_FILES, Loan<DOSE_MONITOR>>(),
            g::par(
                g::send::<CVD_OPERATOR, ETCH_OPERATOR, Loan<PLASMA_INPUT>>(),
                g::par(
                    g::send::<CVD_OPERATOR, ETCH_OPERATOR, Loan<ETCH_POWER>>(),
                    g::send::<CVD_OPERATOR, ETCH_OPERATOR, Loan<ETCH_RESIDENT>>(),
                ),
            ),
        ),
    );
    g::seq(
        boot,
        g::seq(
            all_work,
            g::seq(
                foreign_input_returns,
                g::seq(
                    guest_returns,
                    g::seq(
                        probe_return,
                        g::seq(
                            rie_return,
                            g::seq(monitor_return, g::seq(data_returns, instrument_returns)),
                        ),
                    ),
                ),
            ),
        ),
    )
}

use choreofix::{
    imp::json::{decode, encode},
    shell::{
        ShellError, ShellResult,
        imp::service::{ResourceEffects, ResourceReceipt},
    },
};
use hibana_wasip1_runtime::choreofs::ChoreoFsRequest;
use hibana_wasip1_runtime::protocol::FdReadReq;
use serde_json::json;
fn exposure_completion_receipt(completed: &serde_json::Value) -> ShellResult<u64> {
    let arguments = encode(&completed["arguments"])?;
    InstrumentRequest::<{ Expose::LOGICAL_LABEL }>::try_from(arguments.as_slice())?;
    let result = &completed["result"];
    let receipt = result["data"]["receipt"]
        .as_u64()
        .filter(|receipt| *receipt != 0)
        .ok_or_else(|| ShellError::message("exposure completion has no actual receipt"))?;
    if result["success"] != true
        || result["tool_name"] != "run_stepper_exposure"
        || result["data"]["engineer"] != "LITHOGRAPHER"
        || result["data"]["process"] != "photo_exposure"
        || result["data"]["wafer_loads"]["photo_exposure"].as_u64() != Some(receipt)
    {
        return Err(ShellError::message(
            "exposure completion does not identify its actual wafer",
        ));
    }
    Ok(receipt)
}

fn validate_calibrated_exposure(
    calibration: &serde_json::Value,
    completed: &serde_json::Value,
) -> ShellResult<()> {
    let receipt = exposure_completion_receipt(completed)?;
    let dose_arguments = encode(&calibration["dose"]["arguments"])?;
    InstrumentRequest::<EXPOSURE_DOSE>::try_from(dose_arguments.as_slice())?;
    let dose = &calibration["dose"]["result"];
    let dose_receipt = dose["data"]["receipt"]
        .as_u64()
        .filter(|receipt| *receipt != 0)
        .ok_or_else(|| ShellError::message("stage calibration has no actual dose receipt"))?;
    if dose["success"] != true
        || dose["tool_name"] != "check_monitoring"
        || dose["data"]["engineer"] != "LITHOGRAPHER"
        || dose["data"]["check_type"] != "exposure_dose"
        || dose["data"]["inputs"] != json!([receipt])
        || dose["data"]["wafer_loads"]["photo_exposure"].as_u64() != Some(receipt)
    {
        return Err(ShellError::message(
            "returned stage calibration belongs to a different exposure",
        ));
    }
    let profile_arguments = encode(&calibration["profile"]["arguments"])?;
    InstrumentRequest::<ETCH_PROFILE>::try_from(profile_arguments.as_slice())?;
    let profile = &calibration["profile"]["result"];
    if profile["success"] != true
        || profile["tool_name"] != "run_etch_process"
        || profile["data"]["engineer"] != "LITHOGRAPHER"
        || profile["data"]["process"] != "read_etch_profile_sensors"
        || profile["data"]["receipt"]
            .as_u64()
            .is_none_or(|receipt| receipt == 0)
        || profile["data"]["inputs"] != json!([receipt, dose_receipt])
        || profile["data"]["wafer_loads"]["photo_exposure"].as_u64() != Some(receipt)
    {
        return Err(ShellError::message(
            "returned stage profile belongs to a different exposure or dose",
        ));
    }
    Ok(())
}

// Pure actual-data predicates for the direct medium body. No Endpoint,
// permission flag, request counter or application workflow is stored here.
// Includes Film policy21's measured terminal61/FIFO250 distinction. This
// integration draft still requires the complete app compile and task checks.
const ACTUAL_PATTERN_PUBLICATION: u16 = 1531;
const ACTUAL_PROFILE_CONTINUATION: u16 = 1532;
const ACTUAL_CURRENT_EXPOSURE_FOR_ALIGNMENT132: u16 = 1533;
const ACTUAL_CURRENT_EXPOSURE_FOR_PATTERN1534: u16 = 1534;
const ACTUAL_VALIDATION_PUBLICATION: u16 = 1535;

fn actual_validation_publication(
    state: &core::cell::Cell<Vec<u8>>,
) -> Result<hibana::runtime::resolver::DecisionArm, hibana::runtime::resolver::ResolverError> {
    use hibana::runtime::resolver::{DecisionArm, ResolverError};
    // The sole writer retains the actual bytes after ValidationPublished.
    // Freshness remains the received request's existing semantic check.
    let publication = state.take();
    let available = !publication.is_empty();
    state.set(publication);
    if available {
        Ok(DecisionArm::Left)
    } else {
        Err(ResolverError::unavailable())
    }
}

type FilmMaterialCells<'a> = (
    &'a core::cell::Cell<Option<serde_json::Value>>, // actual53->32 A
    &'a core::cell::Cell<Option<serde_json::Value>>, // actual64/65 sender completion
    &'a core::cell::Cell<Option<serde_json::Value>>, // actual78->82 material250
    &'a core::cell::Cell<Option<serde_json::Value>>, // actual32->78 completion194
    &'a core::cell::Cell<Option<serde_json::Value>>, // actual32->82 terminal Grown61
);

fn received_growth_material_matches(
    growth: &serde_json::Value,
    rate: &serde_json::Value,
    alignment: &serde_json::Value,
) -> bool {
    let receipt = growth["data"]["receipt"].as_u64();
    let rate_receipt = rate["data"]["receipt"].as_u64();
    growth["success"] == true
        && rate["success"] == true
        && alignment["success"] == true
        && receipt.is_some_and(|value| value != 0)
        && rate_receipt.is_some_and(|value| value != 0)
        && growth["data"]["wafer_loads"]["cvd_growth"].as_u64() == receipt
        && rate["data"]["wafer_loads"]["cvd_growth"].as_u64() == receipt
        && alignment["data"]["wafer_loads"]["cvd_growth"].as_u64() == receipt
        && rate["data"]["inputs"]
            .as_array()
            .is_some_and(|values| values.len() == 1 && values[0].as_u64() == receipt)
        && alignment["data"]["inputs"]
            .as_array()
            .is_some_and(|values| {
                values.len() == 2
                    && values[0].as_u64() == receipt
                    && values[1].as_u64() == rate_receipt
            })
}

fn actual_film_material(
    state: &FilmMaterialCells,
) -> Result<hibana::runtime::resolver::DecisionArm, hibana::runtime::resolver::ResolverError> {
    use hibana::runtime::resolver::DecisionArm;
    let alignment = state.0.take();
    let rate = state.1.take();
    let growth = state.2.take();
    let withdrawn_growth = state.4.take();
    // A partial-G Exit is the terminal actual DEP input. Later FIFO250
    // delivery cannot replace the real61 result already received for it.
    let current_growth = withdrawn_growth.as_ref().or(growth.as_ref());
    let valid = match (current_growth, rate.as_ref(), alignment.as_ref()) {
        (Some(growth), Some(rate), Some(alignment)) => {
            received_growth_material_matches(growth, rate, alignment)
        }
        _ => false,
    };
    state.0.set(alignment);
    state.1.set(rate);
    state.2.set(growth);
    state.4.set(withdrawn_growth);
    Ok(if valid {
        DecisionArm::Left
    } else {
        DecisionArm::Right
    })
}

fn actual_growth_or_retry(
    state: &FilmMaterialCells,
) -> Result<hibana::runtime::resolver::DecisionArm, hibana::runtime::resolver::ResolverError> {
    use hibana::runtime::resolver::DecisionArm;
    let alignment = state.0.take();
    let initial = alignment.is_none();
    state.0.set(alignment);
    if initial {
        return Ok(DecisionArm::Left);
    }
    // Fresh G uses194 completion; M uses the F-gated250 material. Both keep
    // actual old results while source predecessors exclude an unfinished load.
    actual_film_material(&(state.0, state.1, state.3, state.3, state.4))
}

fn actual_alignment_result(
    state: &core::cell::Cell<Option<serde_json::Value>>,
) -> Result<hibana::runtime::resolver::DecisionArm, hibana::runtime::resolver::ResolverError> {
    use hibana::runtime::resolver::{DecisionArm, ResolverError};
    let actual = state.take();
    let decision = match actual.as_ref() {
        None => Ok(DecisionArm::Right), // whole-source actual no-A Exit only
        Some(value) => match value.get("success") {
            Some(serde_json::Value::Bool(true)) => Ok(DecisionArm::Left),
            Some(serde_json::Value::Bool(false)) => Ok(DecisionArm::Right),
            _ => Err(ResolverError::reject()),
        },
    };
    state.set(actual);
    decision
}

fn validation_matches_current_fabrication(
    validation: &serde_json::Value,
    exposure: &serde_json::Value,
    alignment: &serde_json::Value,
) -> bool {
    let photo = exposure["result"]["data"]["receipt"].as_u64();
    let growth = alignment["data"]["wafer_loads"]["cvd_growth"].as_u64();
    validation["success"] == true
        && exposure["result"]["success"] == true
        && alignment["success"] == true
        && photo.is_some_and(|value| value != 0)
        && growth.is_some_and(|value| value != 0)
        && validation["data"]["wafer_loads"]["photo_exposure"].as_u64() == photo
        && validation["data"]["wafer_loads"]["cvd_growth"].as_u64() == growth
}
// Pure copies and validation of actual application data. These functions own
// no Endpoint and do not select, poll or perform protocol operations.
fn copy_actual<T: Default + Clone>(actual: &core::cell::Cell<T>) -> T {
    let value = actual.take();
    let copy = value.clone();
    actual.set(value);
    copy
}

fn validation_agrees_with_reports(
    validation: &serde_json::Value,
    measurements: [(&[u8], &[u8]); 3],
) -> bool {
    validation["success"] == true
        && validation["data"]["inputs"]
            .as_array()
            .is_some_and(|inputs| {
                measurements.into_iter().all(|(measured, published)| {
                    measured == published
                        && decode(published).is_ok_and(|reading| {
                            reading["success"] == true
                                && inputs.contains(&reading["data"]["receipt"])
                        })
                })
            })
}

fn current_published_validation(
    (validated, published): (&[u8], &[u8]),
    measurements: [(&[u8], &[u8]); 3],
    exposure: Option<&(serde_json::Value, serde_json::Value)>,
    alignment: Option<&serde_json::Value>,
    rate: Option<&serde_json::Value>,
    growth: Option<&serde_json::Value>,
    material: Option<&serde_json::Value>,
) -> bool {
    if validated != published {
        return false;
    }
    let Ok(validation) = decode(validated) else {
        return false;
    };
    let (Some((exposure, calibration)), Some(alignment), Some(rate), Some(growth), Some(material)) =
        (exposure, alignment, rate, growth, material)
    else {
        return false;
    };
    validation_agrees_with_reports(&validation, measurements)
        && validate_calibrated_exposure(calibration, exposure).is_ok()
        && received_growth_material_matches(growth, rate, alignment)
        && received_growth_material_matches(material, rate, alignment)
        && validation_matches_current_fabrication(&validation, exposure, alignment)
}

fn current_overlay_receipt(
    mount: Option<&serde_json::Value>,
    overlay: Option<&Vec<u8>>,
) -> Option<Vec<u8>> {
    let mount = mount?;
    let bytes = overlay?;
    let overlay = decode(bytes).ok()?;
    let receipt = mount["data"]["receipt"].as_u64()?;
    (mount["success"] == true
        && overlay["success"] == true
        && receipt != 0
        && overlay["data"]["inputs"].as_array().is_some_and(
            |inputs| matches!(inputs.as_slice(), [input] if input.as_u64() == Some(receipt)),
        ))
    .then(|| bytes.clone())
}

type MeasurementCellPair<'a> = (&'a core::cell::Cell<Vec<u8>>, &'a core::cell::Cell<Vec<u8>>);

fn current_validation_data(
    validated: &[u8],
    published: &[u8],
    measurements: [MeasurementCellPair<'_>; 3],
    exposure: &core::cell::Cell<Option<(serde_json::Value, serde_json::Value)>>,
    film: &FilmMaterialCells,
) -> bool {
    let measurements =
        measurements.map(|(measured, report)| (copy_actual(measured), copy_actual(report)));
    let exposure = copy_actual(exposure);
    let alignment = copy_actual(film.0);
    let rate = copy_actual(film.1);
    let material = copy_actual(film.2);
    let growth = copy_actual(film.3);
    let withdrawn_growth = copy_actual(film.4);
    current_published_validation(
        (validated, published),
        measurements
            .each_ref()
            .map(|(measured, report)| (measured.as_slice(), report.as_slice())),
        exposure.as_ref(),
        alignment.as_ref(),
        rate.as_ref(),
        growth.as_ref(),
        withdrawn_growth.as_ref().or(material.as_ref()),
    )
}

use choreofix::{
    imp::projection::rows,
    shell::{
        GUEST_MEMORY_BYTES,
        imp::{bus::Bus, private_fs::PrivateFs},
        localside,
    },
};
use hibana::runtime::{SessionKitStorage, ids::SessionId, program::project};
use hibana_wasip1_runtime::{
    ChoreoFsFile, ChoreoFsFiles, GuestMemory, HibanaWasiGuestStorage,
    choreofs::{ChoreoFsObject, FdSpec, ObjectId},
    protocol::{FdBinding, FdReadRow, FdWriteRow},
};
// Additional pure predicates from the tested Film16 withdrawal source. Values
// are exact accepted DEP request payloads or real Rate result bytes.
fn actual_received_deposition_exit(
    actual: &core::cell::Cell<Option<serde_json::Value>>,
) -> Result<hibana::runtime::resolver::DecisionArm, hibana::runtime::resolver::ResolverError> {
    use hibana::runtime::resolver::{DecisionArm, ResolverError};
    let received = actual.take();
    let decision = match received.as_ref() {
        None | Some(serde_json::Value::Object(_)) => Ok(DecisionArm::Left),
        Some(serde_json::Value::Number(value))
            if value.as_i64().is_some_and(|n| i32::try_from(n).is_ok()) =>
        {
            Ok(DecisionArm::Right)
        }
        _ => Err(ResolverError::reject()),
    };
    actual.set(received);
    decision
}

fn actual_rate_result(
    actual: &core::cell::Cell<Option<serde_json::Value>>,
) -> Result<hibana::runtime::resolver::DecisionArm, hibana::runtime::resolver::ResolverError> {
    use hibana::runtime::resolver::{DecisionArm, ResolverError};
    let received = actual.take();
    let decision = match received.as_ref().and_then(|value| value.get("success")) {
        Some(serde_json::Value::Bool(true)) => Ok(DecisionArm::Left),
        Some(serde_json::Value::Bool(false)) => Ok(DecisionArm::Right),
        _ => Err(ResolverError::reject()),
    };
    actual.set(received);
    decision
}
// Data-only policy draft. No Endpoint, host flag, transport observation or I/O.
fn actual_etch_load_result(
    actual: &core::cell::Cell<Option<serde_json::Value>>,
) -> Result<hibana::runtime::resolver::DecisionArm, hibana::runtime::resolver::ResolverError> {
    use hibana::runtime::resolver::{DecisionArm, ResolverError};
    let received = actual.take();
    let arm = match received.as_ref().map(|value| &value["success"]) {
        None => Ok(DecisionArm::Right),
        Some(serde_json::Value::Bool(true)) => Ok(DecisionArm::Left),
        Some(serde_json::Value::Bool(false)) => Ok(DecisionArm::Right),
        Some(_) => Err(ResolverError::reject()),
    };
    actual.set(received);
    arm
}

// Pure current-material policy. Both Cells contain actual business receipts
// owned by actor67. Source sequencing still excludes unfinished E/P visits.
type PatternPublicationCells<'a> = (
    &'a core::cell::Cell<Option<serde_json::Value>>,
    &'a core::cell::Cell<Option<(serde_json::Value, serde_json::Value)>>,
);

fn actual_pattern_publication(
    state: &PatternPublicationCells,
) -> Result<hibana::runtime::resolver::DecisionArm, hibana::runtime::resolver::ResolverError> {
    use hibana::runtime::resolver::{DecisionArm, ResolverError};
    let pattern = state.0.take();
    let exposure = state.1.take();
    let result = (|| {
        let Some(pattern) = pattern.as_ref() else {
            return Err(ResolverError::unavailable());
        };
        match pattern["success"].as_bool() {
            Some(false) => return Err(ResolverError::unavailable()),
            Some(true) => {}
            None => return Err(ResolverError::reject()),
        }
        let Some((completed, calibration)) = exposure.as_ref() else {
            return Err(ResolverError::unavailable());
        };
        validate_calibrated_exposure(calibration, completed)
            .map_err(|_| ResolverError::reject())?;
        let current_exposure =
            exposure_completion_receipt(completed).map_err(|_| ResolverError::reject())?;
        let pattern_wafer = pattern["data"]["wafer_loads"]["pattern_transfer_etch"]
            .as_u64()
            .filter(|receipt| *receipt != 0)
            .ok_or_else(ResolverError::reject)?;
        if pattern["tool_name"] != "check_monitoring"
            || pattern["data"]["engineer"] != "LITHOGRAPHER"
            || pattern["data"]["check_type"] != "etch_endpoint"
            || pattern["data"]["receipt"]
                .as_u64()
                .is_none_or(|receipt| receipt == 0)
            || pattern["data"]["inputs"] != serde_json::json!([pattern_wafer])
        {
            return Err(ResolverError::reject());
        }
        if pattern["data"]["wafer_loads"]["photo_exposure"].as_u64() != Some(current_exposure) {
            return Err(ResolverError::unavailable());
        }
        Ok(DecisionArm::Left)
    })();
    state.0.set(pattern);
    state.1.set(exposure);
    result
}

// Pure business-data predicates for the proposed single-P-loop source.
// These are not a pending-operation detector: that exclusion is the source
// join before1532 and the source whole-P boundary before1531.
type ExposureProfileCells<'a> = (
    &'a core::cell::Cell<Option<serde_json::Value>>,
    &'a core::cell::Cell<Option<(serde_json::Value, serde_json::Value)>>,
);

fn actual_exposure_profile_continuation(
    state: &ExposureProfileCells,
) -> Result<hibana::runtime::resolver::DecisionArm, hibana::runtime::resolver::ResolverError> {
    use hibana::runtime::resolver::{DecisionArm, ResolverError};
    let publication = state.0.take();
    let calibrated = state.1.take();
    let result = (|| {
        let Some(publication) = publication.as_ref() else {
            return Err(ResolverError::unavailable());
        };
        let current_receipt =
            exposure_completion_receipt(publication).map_err(|_| ResolverError::reject())?;
        let Some((completed, calibration)) = calibrated.as_ref() else {
            return Ok(DecisionArm::Left);
        };
        validate_calibrated_exposure(calibration, completed)
            .map_err(|_| ResolverError::reject())?;
        let calibrated_receipt =
            exposure_completion_receipt(completed).map_err(|_| ResolverError::reject())?;
        if current_receipt == calibrated_receipt {
            if publication != completed {
                return Err(ResolverError::reject());
            }
            Ok(DecisionArm::Right)
        } else {
            Ok(DecisionArm::Left)
        }
    })();
    state.0.set(publication);
    state.1.set(calibrated);
    result
}

type PatternFreshPublicationCells<'a> = (
    &'a core::cell::Cell<Option<serde_json::Value>>,
    &'a core::cell::Cell<Option<(serde_json::Value, serde_json::Value)>>,
    &'a core::cell::Cell<Option<serde_json::Value>>,
    &'a core::cell::Cell<Option<serde_json::Value>>,
);

fn actual_fresh_pattern_publication(
    state: &PatternFreshPublicationCells,
) -> Result<hibana::runtime::resolver::DecisionArm, hibana::runtime::resolver::ResolverError> {
    use hibana::runtime::resolver::{DecisionArm, ResolverError};
    // Keep the proved/tested105 predicate literally unchanged. It checks the
    // actual99 shape and its current calibrated E material before this further
    // equality with the actual physical PatternLoaded85 result.
    // Latest actual242 must match the installed calibration before an old
    // Pattern result may publish Ready. Pending work remains source-owned.
    actual_current_exposure_alignment140(&(state.3, state.1))?;
    actual_pattern_publication(&(state.0, state.1))?;
    let inspection = state.0.take();
    let calibrated = state.1.take();
    let pattern = state.2.take();
    let result = (|| {
        let Some(pattern) = pattern.as_ref() else {
            return Err(ResolverError::unavailable());
        };
        match pattern["success"].as_bool() {
            Some(false) => return Err(ResolverError::unavailable()),
            Some(true) => {}
            None => return Err(ResolverError::reject()),
        }
        let Some(inspection) = inspection.as_ref() else {
            return Err(ResolverError::unavailable());
        };
        let Some((completed, calibration)) = calibrated.as_ref() else {
            return Err(ResolverError::unavailable());
        };
        let exposure =
            exposure_completion_receipt(completed).map_err(|_| ResolverError::reject())?;
        let profile = calibration["profile"]["result"]["data"]["receipt"]
            .as_u64()
            .filter(|receipt| *receipt != 0)
            .ok_or_else(ResolverError::reject)?;
        let actual_pattern = pattern["data"]["receipt"]
            .as_u64()
            .filter(|receipt| *receipt != 0)
            .ok_or_else(ResolverError::reject)?;
        if pattern["tool_name"] != "run_etch_process"
            || pattern["data"]["engineer"] != "LITHOGRAPHER"
            || pattern["data"]["process"] != "pattern_transfer_etch"
            || pattern["data"]["wafer_loads"]["pattern_transfer_etch"].as_u64()
                != Some(actual_pattern)
        {
            return Err(ResolverError::reject());
        }
        if pattern["data"]["inputs"] != serde_json::json!([exposure, profile])
            || pattern["data"]["wafer_loads"]["photo_exposure"].as_u64() != Some(exposure)
            || inspection["data"]["wafer_loads"]["pattern_transfer_etch"].as_u64()
                != Some(actual_pattern)
            || inspection["data"]["inputs"] != serde_json::json!([actual_pattern])
        {
            return Err(ResolverError::unavailable());
        }
        Ok(DecisionArm::Left)
    })();
    state.0.set(inspection);
    state.1.set(calibrated);
    state.2.set(pattern);
    result
}

// Whole-input variant, distinct from the frozen finite111 predicate.
// Initial absence of both actual E records permits the real ordinary input
// choice; that choice must still retain each operation's existing dependency
// gates (notably calibrated E before P). G/Rate live outside this Stage gate.
fn actual_profile_before_stage_input(
    state: &ExposureProfileCells,
) -> Result<hibana::runtime::resolver::DecisionArm, hibana::runtime::resolver::ResolverError> {
    use hibana::runtime::resolver::{DecisionArm, ResolverError};
    let publication = state.0.take();
    let calibrated = state.1.take();
    let initial = publication.is_none() && calibrated.is_none();
    let missing_publication = publication.is_none() && calibrated.is_some();
    state.0.set(publication);
    state.1.set(calibrated);
    if initial {
        Ok(DecisionArm::Right)
    } else if missing_publication {
        Err(ResolverError::reject())
    } else {
        actual_exposure_profile_continuation(state)
    }
}

// Strict current-E policy used by Pattern and Ready. Initial A has a separate
// policy below; the absence of E is never sufficient to perform Pattern.
fn actual_current_exposure_alignment140(
    state: &ExposureProfileCells,
) -> Result<hibana::runtime::resolver::DecisionArm, hibana::runtime::resolver::ResolverError> {
    use hibana::runtime::resolver::{DecisionArm, ResolverError};
    match actual_exposure_profile_continuation(state)? {
        DecisionArm::Right => Ok(DecisionArm::Left),
        DecisionArm::Left => Err(ResolverError::unavailable()),
    }
}

fn actual_current_exposure_alignment(
    state: &ExposureProfileCells,
) -> Result<hibana::runtime::resolver::DecisionArm, hibana::runtime::resolver::ResolverError> {
    use hibana::runtime::resolver::{DecisionArm, ResolverError};
    match actual_profile_before_stage_input(state)? {
        DecisionArm::Right => Ok(DecisionArm::Left),
        DecisionArm::Left => Err(ResolverError::unavailable()),
    }
}

// Unadopted Pattern23/Film61 body; final corresponding global is still required.
// All active children return the actual values they received. The handback
// block starts only after every guest, reader, producer and service has ended.

// These helpers format actual data only; they contain no Endpoint operation.
fn physical_completion(
    arguments: serde_json::Value,
    result: serde_json::Value,
) -> serde_json::Value {
    json!({"arguments": arguments, "result": result})
}
fn owner_guest_buffer() -> Vec<u8> {
    vec![0; GUEST_MEMORY_BYTES]
}
fn owner_operation_error(label: u8) -> ShellError {
    ShellError::message(format!("unexpected direct Stepper operation {label}"))
}

#[hibana_runtime::scope]
pub async fn run(path: &str) -> ShellResult<()> {
    let source = source();
    let input_p = project::<MONITOR_INPUT>(&source);
    let probe_p = project::<PROBE>(&source);
    let meter_p = project::<METER>(&source);
    let sensor_p = project::<SENSOR>(&source);
    let publisher_p = project::<PUBLISHER>(&source);
    let vm_p = project::<LITHO>(&source);
    let file_p = project::<LITHO_INBOX>(&source);
    let photo_finish_file_p = project::<PHOTO_FINISH_FILE>(&source);
    let photo_finish_data_p = project::<PHOTO_FINISH_DATA>(&source);
    let pattern_ready_file_p = project::<PATTERN_READY_FILE>(&source);
    let pattern_ready_metadata_p = project::<PATTERN_READY_METADATA>(&source);
    let dose_result_file_p = project::<DOSE_RESULT_FILE>(&source);
    let profile_result_file_p = project::<PROFILE_RESULT_FILE>(&source);
    let dose_result_data_p = project::<DOSE_RESULT_DATA>(&source);
    let profile_result_data_p = project::<PROFILE_RESULT_DATA>(&source);
    let film_measure_file_p = project::<FILM_MEASURE_FILE>(&source);
    let film_measure_metadata_p = project::<FILM_MEASURE_METADATA>(&source);
    let dose_object_metadata_p = project::<DOSE_OBJECT_METADATA>(&source);
    let profile_object_metadata_p = project::<PROFILE_OBJECT_METADATA>(&source);
    let meta_p = project::<LITHO_FILES>(&source);
    let term_p = project::<LITHO_TERM>(&source);
    let dep_p = project::<DEP>(&source);
    let dep_file_p = project::<DEP_INBOX>(&source);
    let dep_meta_p = project::<DEP_FILES>(&source);
    let dep_term_p = project::<DEP_TERM>(&source);
    let cvd_p = project::<CVD_STAGE>(&source);
    let cvd_operator_p = project::<CVD_OPERATOR>(&source);
    let fab_files_p = project::<FAB_FILES>(&source);
    let stepper_p = project::<STEPPER>(&source);
    let stage_p = project::<STAGE>(&source);
    let dose_monitor_p = project::<DOSE_MONITOR>(&source);
    let monitor_p = project::<MONITOR>(&source);
    let wafer_p = project::<PATTERN_WAFER>(&source);
    let pattern_check_p = project::<PATTERN_CHECK>(&source);
    let pattern_files_p = project::<PATTERN_FILES>(&source);
    let operator_p = project::<ETCH_OPERATOR>(&source);
    let plasma_p = project::<PLASMA_INPUT>(&source);
    let power_p = project::<ETCH_POWER>(&source);
    let rie_p = project::<RIE>(&source);
    let etcher_p = project::<ETCH>(&source);
    let etch_file_p = project::<ETCH_INBOX>(&source);
    let etch_metadata_p = project::<ETCH_FILES>(&source);
    let etch_calibration_p = project::<ETCH_CALIBRATION_FILE>(&source);
    let etch_calibration_data_p = project::<ETCH_CALIBRATION_DATA>(&source);
    let etch_term_p = project::<ETCH_TERM>(&source);
    let etch_resident_p = project::<ETCH_RESIDENT>(&source);
    let measure_p = project::<MEASURER>(&source);
    let measure_file_p = project::<MEASURE_FILE>(&source);
    let measure_meta_p = project::<MEASURE_FILES>(&source);
    let etch_measure_file_p = project::<ETCH_MEASURE_FILE>(&source);
    let etch_measure_meta_p = project::<ETCH_MEASURE_FILES>(&source);
    let measure_term_p = project::<MEASURE_TERM>(&source);
    let metrology_p = project::<METROLOGY>(&source);
    let controller_p = project::<CONTROL>(&source);
    let control_file_p = project::<CONTROL_FILE>(&source);
    let control_meta_p = project::<CONTROL_FILES>(&source);
    let control_term_p = project::<CONTROL_TERM>(&source);
    let integration_p = project::<ENGINEER>(&source);
    let integration_file_p = project::<WAFER>(&source);
    let integration_meta_p = project::<ALIGNER>(&source);
    let integration_term_p = project::<TERMINAL>(&source);
    let reference_file_p = project::<REFERENCE_FILE>(&source);
    let reference_file_data_p = project::<REFERENCE_FILE_DATA>(&source);
    let final_cd_file_p = project::<FINAL_CD_FILE>(&source);
    let final_cd_file_data_p = project::<FINAL_CD_FILE_DATA>(&source);
    let thickness_file_p = project::<THICKNESS_FILE>(&source);
    let thickness_file_data_p = project::<THICKNESS_FILE_DATA>(&source);
    let grown_data_p = project::<GROWN_DATA>(&source);
    let alignment_data_p = project::<ALIGNMENT_DATA>(&source);
    let exposure_result_data_p = project::<EXPOSURE_RESULT_DATA>(&source);
    let film_growth_data_p = project::<FILM_GROWTH_DATA>(&source);
    let film_result_data_p = project::<FILM_RESULT_DATA>(&source);
    let film_result_producer_p = project::<FILM_RESULT_PRODUCER>(&source);
    const SESSION: u32 = 151;
    let roles = [
        ("GROWN_DATA", GROWN_DATA),
        ("ALIGNMENT_DATA", ALIGNMENT_DATA),
        ("FILM_GROWTH_DATA", FILM_GROWTH_DATA),
        ("FILM_RESULT_DATA", FILM_RESULT_DATA),
        ("FILM_RESULT_PRODUCER", FILM_RESULT_PRODUCER),
        ("PUBLISHER", PUBLISHER),
        ("REFERENCE_FILE", REFERENCE_FILE),
        ("REFERENCE_FILE_DATA", REFERENCE_FILE_DATA),
        ("FINAL_CD_FILE", FINAL_CD_FILE),
        ("FINAL_CD_FILE_DATA", FINAL_CD_FILE_DATA),
        ("THICKNESS_FILE", THICKNESS_FILE),
        ("THICKNESS_FILE_DATA", THICKNESS_FILE_DATA),
        ("LITHO", LITHO),
        ("LITHO_INBOX", LITHO_INBOX),
        ("PHOTO_FINISH_FILE", PHOTO_FINISH_FILE),
        ("PHOTO_FINISH_DATA", PHOTO_FINISH_DATA),
        ("PATTERN_READY_FILE", PATTERN_READY_FILE),
        ("PATTERN_READY_METADATA", PATTERN_READY_METADATA),
        ("DOSE_RESULT_FILE", DOSE_RESULT_FILE),
        ("PROFILE_RESULT_FILE", PROFILE_RESULT_FILE),
        ("DOSE_RESULT_DATA", DOSE_RESULT_DATA),
        ("PROFILE_RESULT_DATA", PROFILE_RESULT_DATA),
        ("EXPOSURE_RESULT_DATA", EXPOSURE_RESULT_DATA),
        ("FILM_MEASURE_FILE", FILM_MEASURE_FILE),
        ("FILM_MEASURE_METADATA", FILM_MEASURE_METADATA),
        ("DOSE_OBJECT_METADATA", DOSE_OBJECT_METADATA),
        ("PROFILE_OBJECT_METADATA", PROFILE_OBJECT_METADATA),
        ("LITHO_FILES", LITHO_FILES),
        ("LITHO_TERM", LITHO_TERM),
        ("DEP", DEP),
        ("DEP_INBOX", DEP_INBOX),
        ("DEP_FILES", DEP_FILES),
        ("DEP_TERM", DEP_TERM),
        ("CVD_STAGE", CVD_STAGE),
        ("CVD_OPERATOR", CVD_OPERATOR),
        ("FAB_FILES", FAB_FILES),
        ("METER", METER),
        ("SENSOR", SENSOR),
        ("MONITOR_INPUT", MONITOR_INPUT),
        ("PROBE", PROBE),
        ("STEPPER", STEPPER),
        ("STAGE", STAGE),
        ("DOSE_MONITOR", DOSE_MONITOR),
        ("MONITOR", MONITOR),
        ("PATTERN_WAFER", PATTERN_WAFER),
        ("PATTERN_CHECK", PATTERN_CHECK),
        ("PATTERN_FILES", PATTERN_FILES),
        ("ETCH_OPERATOR", ETCH_OPERATOR),
        ("PLASMA_INPUT", PLASMA_INPUT),
        ("ETCH_POWER", ETCH_POWER),
        ("RIE", RIE),
        ("ETCH", ETCH),
        ("ETCH_INBOX", ETCH_INBOX),
        ("ETCH_FILES", ETCH_FILES),
        ("ETCH_CALIBRATION_FILE", ETCH_CALIBRATION_FILE),
        ("ETCH_CALIBRATION_DATA", ETCH_CALIBRATION_DATA),
        ("ETCH_TERM", ETCH_TERM),
        ("ETCH_RESIDENT", ETCH_RESIDENT),
        ("MEASURER", MEASURER),
        ("MEASURE_FILE", MEASURE_FILE),
        ("MEASURE_FILES", MEASURE_FILES),
        ("MEASURE_TERM", MEASURE_TERM),
        ("METROLOGY", METROLOGY),
        ("ETCH_MEASURE_FILE", ETCH_MEASURE_FILE),
        ("ETCH_MEASURE_FILES", ETCH_MEASURE_FILES),
        ("CONTROL", CONTROL),
        ("CONTROL_FILE", CONTROL_FILE),
        ("CONTROL_FILES", CONTROL_FILES),
        ("CONTROL_TERM", CONTROL_TERM),
        ("ENGINEER", ENGINEER),
        ("WAFER", WAFER),
        ("ALIGNER", ALIGNER),
        ("TERMINAL", TERMINAL),
    ]
    .into_iter()
    .collect::<std::collections::BTreeMap<_, _>>();
    let labels = [
        ("FilmUnreleased", FilmUnreleased::LOGICAL_LABEL),
        ("Exit", Exit::LOGICAL_LABEL),
        ("FileExit", FileExit::LOGICAL_LABEL),
        ("EtchLoaded", EtchLoaded::LOGICAL_LABEL),
        ("ReadExposed", ReadExposed::LOGICAL_LABEL),
        ("ReadDose", ReadDose::LOGICAL_LABEL),
        ("ReadProfile", ReadProfile::LOGICAL_LABEL),
        ("ReadPattern", ReadPattern::LOGICAL_LABEL),
        (
            "PublishedReaderClosed",
            PublishedReaderClosed::LOGICAL_LABEL,
        ),
        ("PatternReadyClosed", PatternReadyClosed::LOGICAL_LABEL),
        ("PatternReadyEof", PatternReadyEof::LOGICAL_LABEL),
        (
            "PatternMeasurementsClosed",
            PatternMeasurementsClosed::LOGICAL_LABEL,
        ),
        ("GrownClosed", GrownClosed::LOGICAL_LABEL),
        ("GrowthMaterialClosed", GrowthMaterialClosed::LOGICAL_LABEL),
        (
            "AlignmentResultClosed",
            AlignmentResultClosed::LOGICAL_LABEL,
        ),
        ("GrowthCompletion", GrowthCompletion::LOGICAL_LABEL),
        ("ReadGrown", ReadGrown::LOGICAL_LABEL),
        ("ReadAlignmentResult", ReadAlignmentResult::LOGICAL_LABEL),
        ("GrownReaderClosed", GrownReaderClosed::LOGICAL_LABEL),
        (
            "AlignmentReaderClosed",
            AlignmentReaderClosed::LOGICAL_LABEL,
        ),
        ("ReadFilmReading", ReadFilmReading::LOGICAL_LABEL),
        ("FilmReaderClosed", FilmReaderClosed::LOGICAL_LABEL),
        (
            "AlignmentProducerClosed",
            AlignmentProducerClosed::LOGICAL_LABEL,
        ),
        ("AlignmentInputClosed", AlignmentInputClosed::LOGICAL_LABEL),
        ("ProbeInputClosed", ProbeInputClosed::LOGICAL_LABEL),
        ("GrowthMaterial", GrowthMaterial::LOGICAL_LABEL),
        ("FilmGrowthClosed", FilmGrowthClosed::LOGICAL_LABEL),
        (
            "MeasurementCompletion",
            MeasurementCompletion::LOGICAL_LABEL,
        ),
        ("FilmResultClosed", FilmResultClosed::LOGICAL_LABEL),
        ("MaterialRead", MaterialRead::LOGICAL_LABEL),
        ("Loan", Loan::<REFERENCE_FILE>::LOGICAL_LABEL),
        ("Expose", Expose::LOGICAL_LABEL),
        ("Exposed", Exposed::LOGICAL_LABEL),
        ("ExposurePublication", ExposurePublication::LOGICAL_LABEL),
        ("Dose", EXPOSURE_DOSE),
        ("DosePassed", DosePassed::LOGICAL_LABEL),
        ("DoseFailed", DoseFailed::LOGICAL_LABEL),
        ("Profile", ETCH_PROFILE),
        ("ProfileReading", ProfileReading::LOGICAL_LABEL),
        ("ProfilePassed", ProfilePassed::LOGICAL_LABEL),
        ("ProfileFailed", ProfileFailed::LOGICAL_LABEL),
        ("ExposureCompletion", ExposureCompletion::LOGICAL_LABEL),
        ("ProfileCompletion", ProfileCompletion::LOGICAL_LABEL),
        ("DoseCompletion", DoseCompletion::LOGICAL_LABEL),
        ("DoseResultClosed", DoseResultClosed::LOGICAL_LABEL),
        ("ProfileResultClosed", ProfileResultClosed::LOGICAL_LABEL),
        ("ExposureResultClosed", ExposureResultClosed::LOGICAL_LABEL),
        (
            "PatternMaterialClosed",
            PatternMaterialClosed::LOGICAL_LABEL,
        ),
        ("Rate", DEPOSITION_RATE),
        ("RateResult", RateResult::LOGICAL_LABEL),
        ("RatePassed", RatePassed::LOGICAL_LABEL),
        ("RateFailed", RateFailed::LOGICAL_LABEL),
        ("Permit", SensorPermit::<DEPOSITION_RATE>::LOGICAL_LABEL),
        ("SampleResult", SampleResult::LOGICAL_LABEL),
        ("Growth", Growth::LOGICAL_LABEL),
        ("Grown", Grown::LOGICAL_LABEL),
        ("ReadAlignment", DEPOSITOR_ALIGNMENT),
        ("AlignmentReading", AlignmentReading::LOGICAL_LABEL),
        ("AlignmentPassed", AlignmentPassed::LOGICAL_LABEL),
        ("AlignmentFailed", AlignmentFailed::LOGICAL_LABEL),
        ("ReleaseFilm", ReleaseFilm::LOGICAL_LABEL),
        ("FilmNotice", FilmNotice::LOGICAL_LABEL),
        ("FilmClosed", FilmClosed::LOGICAL_LABEL),
        ("Pattern", PatternEtch::LOGICAL_LABEL),
        (
            "ChamberPermit",
            ChamberPermit::<PATTERN_ETCH>::LOGICAL_LABEL,
        ),
        ("PatternLoaded", PatternLoaded::LOGICAL_LABEL),
        ("PatternResult", PatternResult::LOGICAL_LABEL),
        ("PatternInputClosed", PatternInputClosed::LOGICAL_LABEL),
        ("PatternResultClosed", PatternResultClosed::LOGICAL_LABEL),
        ("MountedWafer", MountedWafer::<PATTERN_WAFER>::LOGICAL_LABEL),
        ("EtchResidentTransfer", EtchResidentTransfer::LOGICAL_LABEL),
        ("PatternFailed", PatternFailed::LOGICAL_LABEL),
        ("Endpoint", ETCH_ENDPOINT),
        ("EndpointPassed", EndpointPassed::LOGICAL_LABEL),
        ("EndpointFailed", EndpointFailed::LOGICAL_LABEL),
        ("ClearedPattern", ClearedPattern::LOGICAL_LABEL),
        ("ReleasePattern", ReleasePattern::LOGICAL_LABEL),
        ("PatternReady", FabReady::<LITHO_INBOX>::LOGICAL_LABEL),
        ("CD", CD),
        ("RequestReport", RequestReport::LOGICAL_LABEL),
        ("PatternReport", PatternReport::LOGICAL_LABEL),
        ("Thickness", THICKNESS),
        ("RequestFilmReport", RequestFilmReport::LOGICAL_LABEL),
        ("ReadFilmReport", ReadFilmReport::LOGICAL_LABEL),
        ("FilmReport", FilmReport::LOGICAL_LABEL),
        ("FilmDone", FilmDone::LOGICAL_LABEL),
        ("ReactiveEtch", ReactiveEtch::LOGICAL_LABEL),
        ("EtchResult", EtchResult::LOGICAL_LABEL),
        ("EtchRate", ETCH_RATE),
        ("EtchFailed", EtchFailed::LOGICAL_LABEL),
        ("EtcherClosed", EtcherClosed::LOGICAL_LABEL),
        ("Stress", Stress::LOGICAL_LABEL),
        ("StressReading", StressReading::LOGICAL_LABEL),
        ("EtchCalibrated", EtchCalibrated::LOGICAL_LABEL),
        ("ReleaseEtch", ReleaseEtch::LOGICAL_LABEL),
        ("EtchNotice", EtchNotice::LOGICAL_LABEL),
        ("EtchNoticeClosed", EtchNoticeClosed::LOGICAL_LABEL),
        ("EtchProfile", PROFILE),
        ("RequestProfileReport", RequestProfileReport::LOGICAL_LABEL),
        ("EtchProfileReport", EtchProfileReport::LOGICAL_LABEL),
        ("ReadEtchReport", ReadEtchReport::LOGICAL_LABEL),
        ("CrossReference", CrossReference::LOGICAL_LABEL),
        ("CrossReferenceResult", CrossReferenceResult::LOGICAL_LABEL),
        (
            "ConfirmValidation",
            Confirmation::<ALL_VALIDATED>::LOGICAL_LABEL,
        ),
        ("PublicationResult", PublicationResult::LOGICAL_LABEL),
        ("ValidationPublished", ValidationPublished::LOGICAL_LABEL),
        (
            "ReferenceValidationRefused",
            ReferenceValidationRefused::LOGICAL_LABEL,
        ),
        ("ValidationRefused", ValidationRefused::LOGICAL_LABEL),
        ("ReadValidation", ReadValidation::LOGICAL_LABEL),
        ("Validated", Validated::LOGICAL_LABEL),
        ("LithographerValidation", CONFIRM_LITHO),
        ("DepositorValidation", CONFIRM_DEP),
        ("EtcherValidation", CONFIRM_ETCH),
        ("ReferenceMounted", ReferenceMounted::LOGICAL_LABEL),
        ("ReferenceDenied", ReferenceDenied::LOGICAL_LABEL),
        ("ReferenceStage", ReferenceStage::LOGICAL_LABEL),
        ("CdStage", CdStage::LOGICAL_LABEL),
        ("FinalCd", FINAL_CD),
        ("ThicknessStage", ThicknessStage::LOGICAL_LABEL),
        ("ThicknessVerification", THICKNESS_VERIFICATION),
        ("ThicknessReady", ThicknessReady::LOGICAL_LABEL),
        ("ThicknessDenied", ThicknessDenied::LOGICAL_LABEL),
        ("ReferenceDatum", REFERENCE_DATUM),
        ("DatumPassed", DatumPassed::LOGICAL_LABEL),
        ("DatumFailed", DatumFailed::LOGICAL_LABEL),
        ("ReferenceClosed", ReferenceClosed::LOGICAL_LABEL),
        ("CdClosed", CdClosed::LOGICAL_LABEL),
        ("ThicknessClosed", ThicknessClosed::LOGICAL_LABEL),
        ("Mount", Mount::LOGICAL_LABEL),
        ("Mounted", Mounted::LOGICAL_LABEL),
        ("Measure", Measure::LOGICAL_LABEL),
        ("Measured", Measured::LOGICAL_LABEL),
        ("OverlayFailed", OverlayFailed::LOGICAL_LABEL),
        ("OverlayPassed", OverlayPassed::LOGICAL_LABEL),
        ("OverlayReceipt", OverlayReceipt::LOGICAL_LABEL),
        ("OverlayMissing", OverlayMissing::LOGICAL_LABEL),
        ("FilmOverlayReceipt", FilmOverlayReceipt::LOGICAL_LABEL),
        ("FilmOverlayMissing", FilmOverlayMissing::LOGICAL_LABEL),
        ("FilmIntegrity", FilmIntegrity::LOGICAL_LABEL),
        ("FilmIntegrityResult", FilmResult::LOGICAL_LABEL),
        ("EtchUniformity", Uniformity::LOGICAL_LABEL),
        ("EtchUniformityResult", UniformityResult::LOGICAL_LABEL),
        ("FilmInspection", FilmInspection::LOGICAL_LABEL),
        ("EtchInspection", EtchInspection::LOGICAL_LABEL),
        ("PublishDisposition", PublishDisposition::LOGICAL_LABEL),
        ("DispositionPublished", DispositionPublished::LOGICAL_LABEL),
        ("LithographerDisposition", LITHO_DISPOSITION),
        ("DepositorDisposition", DEP_DISPOSITION),
        ("EtcherDisposition", ETCH_DISPOSITION),
    ]
    .into_iter()
    .collect::<std::collections::BTreeMap<_, _>>();
    let programs = [
        rows(&grown_data_p),
        rows(&alignment_data_p),
        rows(&exposure_result_data_p),
        rows(&film_growth_data_p),
        rows(&film_result_data_p),
        rows(&film_result_producer_p),
        rows(&publisher_p),
        rows(&reference_file_p),
        rows(&reference_file_data_p),
        rows(&final_cd_file_p),
        rows(&final_cd_file_data_p),
        rows(&thickness_file_p),
        rows(&thickness_file_data_p),
        rows(&vm_p),
        rows(&file_p),
        rows(&photo_finish_file_p),
        rows(&photo_finish_data_p),
        rows(&pattern_ready_file_p),
        rows(&pattern_ready_metadata_p),
        rows(&dose_result_file_p),
        rows(&profile_result_file_p),
        rows(&dose_result_data_p),
        rows(&profile_result_data_p),
        rows(&film_measure_file_p),
        rows(&film_measure_metadata_p),
        rows(&dose_object_metadata_p),
        rows(&profile_object_metadata_p),
        rows(&meta_p),
        rows(&term_p),
        rows(&stepper_p),
        rows(&stage_p),
        rows(&dose_monitor_p),
        rows(&monitor_p),
        rows(&wafer_p),
        rows(&pattern_check_p),
        rows(&pattern_files_p),
        rows(&dep_p),
        rows(&dep_file_p),
        rows(&dep_meta_p),
        rows(&dep_term_p),
        rows(&cvd_p),
        rows(&cvd_operator_p),
        rows(&fab_files_p),
        rows(&sensor_p),
        rows(&meter_p),
        rows(&input_p),
        rows(&probe_p),
        rows(&operator_p),
        rows(&plasma_p),
        rows(&power_p),
        rows(&rie_p),
        rows(&etcher_p),
        rows(&etch_file_p),
        rows(&etch_metadata_p),
        rows(&etch_calibration_p),
        rows(&etch_calibration_data_p),
        rows(&etch_term_p),
        rows(&etch_resident_p),
        rows(&measure_p),
        rows(&measure_file_p),
        rows(&measure_meta_p),
        rows(&etch_measure_file_p),
        rows(&etch_measure_meta_p),
        rows(&measure_term_p),
        rows(&metrology_p),
        rows(&controller_p),
        rows(&control_file_p),
        rows(&control_meta_p),
        rows(&control_term_p),
        rows(&integration_p),
        rows(&integration_file_p),
        rows(&integration_meta_p),
        rows(&integration_term_p),
    ];
    let projection = json!({"type":"compiled_projection","format_version":1,"task":"15M","session":SESSION,
        "roles":roles,"labels":labels,"programs":programs.as_slice()});
    if path == "--projection" {
        println!("{projection}");
        return Ok(());
    }

    let module = std::fs::read(path)?;
    let session = SessionId::new(SESSION);
    let (
        mut connection,
        mut io,
        [
            shell,
            dep_shell,
            etch_shell,
            measure_shell,
            control_shell,
            integration_shell,
        ],
    ) = Bus::open(
        [
            "LITHOGRAPHER",
            "DEPOSITOR",
            "ETCHER",
            "METROLOGY_ENGINEER",
            "PROCESS_CONTROLLER",
            "INTEGRATION_ENGINEER",
        ],
        [
            (session, GROWN_DATA),
            (session, ALIGNMENT_DATA),
            (session, EXPOSURE_RESULT_DATA),
            (session, FILM_GROWTH_DATA),
            (session, FILM_RESULT_DATA),
            (session, FILM_RESULT_PRODUCER),
            (session, METROLOGY),
            (session, LITHO_INBOX),
            (session, PHOTO_FINISH_FILE),
            (session, MONITOR),
            (session, PHOTO_FINISH_DATA),
            (session, PATTERN_READY_FILE),
            (session, DOSE_RESULT_FILE),
            (session, PROFILE_RESULT_FILE),
            (session, DOSE_RESULT_DATA),
            (session, PROFILE_RESULT_DATA),
            (session, FILM_MEASURE_FILE),
            (session, FINAL_CD_FILE),
            (session, THICKNESS_FILE),
            (session, REFERENCE_FILE),
            (session, DEP_INBOX),
            (session, CVD_STAGE),
            (session, ETCH_INBOX),
            (session, ETCH_CALIBRATION_FILE),
            (session, ETCH_RESIDENT),
            (session, METER),
            (session, MONITOR_INPUT),
            (session, PROBE),
            (session, STAGE),
            (session, DOSE_MONITOR),
            (session, STEPPER),
            (session, PATTERN_WAFER),
            (session, PLASMA_INPUT),
            (session, PATTERN_CHECK),
            (session, RIE),
            (session, ETCH_POWER),
            (session, MEASURE_FILE),
            (session, ETCH_MEASURE_FILE),
            (session, CONTROL_FILE),
            (session, WAFER),
        ],
    );
    let (bus, effects) = connection.split();
    bus.projected(projection);
    let capture = |event| bus.capture(event);
    let mut slab = vec![0; 1024 * 1024];
    // Inline run data/resolver bindings. Each writer is a concrete actual receive
    // or sender completion listed in ACTUAL_DATA_WRITERS29 and its later deltas.
    // No request clears any result. The global retains all branch/custody authority.
    let actual_alignment_data = core::cell::Cell::new(None);
    let actual_rate_data = core::cell::Cell::new(None);
    let actual_growth_data = core::cell::Cell::new(None);
    let actual_material_data = core::cell::Cell::new(None);
    // Sole writer: exact terminal Grown61 received by DATA82. FIFO250 writes only
    // actual_material_data and never clears or overwrites this actual result.
    let actual_withdrawal_data = core::cell::Cell::new(None);
    let actual_deposition_input = core::cell::Cell::new(None);
    let actual_exposure_data = core::cell::Cell::new(None);
    // Actor67 actual data. Sole writer6, after committing actual242.
    let actual_exposure_publication = core::cell::Cell::new(None);
    // Actor67 actual physical P result. Sole writer44, after85 or first86 to47.
    let actual_pattern_outcome = core::cell::Cell::new(None);
    let profile_continuation_data = (&actual_exposure_publication, &actual_exposure_data);
    // Actor67 actual physical Reactive result;44 writes only after70/71commit.
    let actual_etch_load = core::cell::Cell::new(None);
    // Actor67 data only. DATA66 writes from its actual99/86 receives, keeping the
    // same received bytes as its private material. MONITOR21 at37 does not access
    // this resolver data. No P request resets the actual material value.
    let actual_pattern_material = core::cell::Cell::new(None);
    let pattern_publication_data = (
        &actual_pattern_material,
        &actual_exposure_data,
        &actual_pattern_outcome,
        &actual_exposure_publication,
    );
    // Only DATA83's actual252 receive writes this exact completed result.
    let actual_film_measurement = core::cell::Cell::new(Vec::<u8>::new());
    // Same actual publication bytes used by MET7; only a completed positive
    // ValidationPublished send writes this value. No request clears it.
    let actual_published_validation = core::cell::Cell::new(Vec::new());
    let material_state = (
        &actual_alignment_data,
        &actual_rate_data,
        &actual_material_data,
        &actual_growth_data,
        &actual_withdrawal_data,
    );
    let mut storage = SessionKitStorage::uninit();
    let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
    rv.set_resolver(
        &cvd_operator_p,
        hibana::runtime::resolver::ResolverRef::<ACTUAL_ALIGNMENT_RESULT>::decision_state(
            &actual_alignment_data,
            actual_alignment_result,
        ),
    )
    .map_err(|error| ShellError::message(format!("actual A result resolver: {error:?}")))?;
    rv.set_resolver(
        &cvd_operator_p,
        hibana::runtime::resolver::ResolverRef::<ACTUAL_LOAD_CONTINUATION>::decision_state(
            &material_state,
            actual_growth_or_retry,
        ),
    )
    .map_err(|error| ShellError::message(format!("actual G continuation resolver: {error:?}")))?;
    rv.set_resolver(
        &cvd_operator_p,
        hibana::runtime::resolver::ResolverRef::<ACTUAL_FILM_MATERIAL>::decision_state(
            &material_state,
            actual_film_material,
        ),
    )
    .map_err(|error| ShellError::message(format!("actual Film material resolver: {error:?}")))?;
    rv.set_resolver(
        &cvd_operator_p,
        hibana::runtime::resolver::ResolverRef::<ACTUAL_RATE_RESULT>::decision_state(
            &actual_rate_data,
            actual_rate_result,
        ),
    )
    .map_err(|error| ShellError::message(format!("actual Rate result resolver: {error:?}")))?;
    rv.set_resolver(
        &cvd_operator_p,
        hibana::runtime::resolver::ResolverRef::<ACTUAL_DEPOSITION_EXIT>::decision_state(
            &actual_deposition_input,
            actual_received_deposition_exit,
        ),
    )
    .map_err(|error| ShellError::message(format!("actual DEP request resolver: {error:?}")))?;
    rv.set_resolver(
        &cvd_operator_p,
        hibana::runtime::resolver::ResolverRef::<ACTUAL_ETCH_LOAD_RESULT>::decision_state(
            &actual_etch_load,
            actual_etch_load_result,
        ),
    )
    .map_err(|error| ShellError::message(format!("actual etch load resolver: {error:?}")))?;
    rv.set_resolver(
        &cvd_operator_p,
        hibana::runtime::resolver::ResolverRef::<ACTUAL_PATTERN_PUBLICATION>::decision_state(
            &pattern_publication_data,
            actual_fresh_pattern_publication,
        ),
    )
    .map_err(|error| {
        ShellError::message(format!("actual Pattern publication resolver: {error:?}"))
    })?;
    rv.set_resolver(
        &cvd_operator_p,
        hibana::runtime::resolver::ResolverRef::<ACTUAL_PROFILE_CONTINUATION>::decision_state(
            &profile_continuation_data,
            actual_profile_before_stage_input,
        ),
    )
    .map_err(|error| {
        ShellError::message(format!("actual Profile continuation resolver: {error:?}"))
    })?;
    rv.set_resolver(&cvd_operator_p,
    hibana::runtime::resolver::ResolverRef::<ACTUAL_CURRENT_EXPOSURE_FOR_ALIGNMENT132>::decision_state(
        &profile_continuation_data, actual_current_exposure_alignment))
    .map_err(|error| ShellError::message(format!("actual current E/A resolver: {error:?}")))?;
    rv.set_resolver(&cvd_operator_p,
    hibana::runtime::resolver::ResolverRef::<ACTUAL_CURRENT_EXPOSURE_FOR_PATTERN1534>::decision_state(
        &profile_continuation_data, actual_current_exposure_alignment140))
    .map_err(|error| ShellError::message(format!("actual current E/P resolver: {error:?}")))?;
    rv.set_resolver(
        &cvd_operator_p,
        hibana::runtime::resolver::ResolverRef::<ACTUAL_VALIDATION_PUBLICATION>::decision_state(
            &actual_published_validation,
            actual_validation_publication,
        ),
    )
    .map_err(|error| {
        ShellError::message(format!("actual validation publication resolver: {error:?}"))
    })?;
    rv.observe(&capture);
    let tap = rv.tap();
    // Inline bootstrap for medium::run; uncompiled integration draft.
    // These are the source's 38 actual initial transfers, in a legal serial order
    // of its seq/par graph. No application helper chooses or wraps a protocol step.
    // Every resource variable below holds the actual value received from its real
    // initial owner. Source05's corresponding final paths are in RETURN_INVENTORY05.
    let mut cvd_operator = rv.enter(session, &cvd_operator_p)?;
    let mut fab_files = rv.enter(session, &fab_files_p)?;
    let mut measurer = rv.enter(session, &measure_p)?;
    let metrology = rv.enter(session, &metrology_p)?;
    measurer.send::<Loan<METROLOGY>>(metrology).await?;
    let mut metrology = cvd_operator.recv::<Loan<METROLOGY>>().await?;

    let mut cvd_metadata = rv.enter(session, &dep_meta_p)?;
    let cvd_stage = rv.enter(session, &cvd_p)?;
    cvd_metadata.send::<Loan<CVD_STAGE>>(cvd_stage).await?;
    let mut cvd_stage = cvd_operator.recv::<Loan<CVD_STAGE>>().await?;

    let mut photo_metadata = rv.enter(session, &meta_p)?;
    let dose_monitor = rv.enter(session, &dose_monitor_p)?;
    photo_metadata
        .send::<Loan<DOSE_MONITOR>>(dose_monitor)
        .await?;
    let mut dose_monitor = fab_files.recv::<Loan<DOSE_MONITOR>>().await?;
    // STEP6's projected initial actor is67. It attaches to the already entered67;
    // it is not invented as a file11 resource or as another host actor.
    let mut stepper = rv.enter(session, &stepper_p)?;
    let stage = rv.enter(session, &stage_p)?;
    let litho_inbox = rv.enter(session, &file_p)?;
    photo_metadata
        .send::<Loan<LITHO_INBOX>>(litho_inbox)
        .await?;
    let litho_inbox = stepper.recv::<Loan<LITHO_INBOX>>().await?;
    let photo_finish = rv.enter(session, &photo_finish_file_p)?;
    photo_metadata
        .send::<Loan<PHOTO_FINISH_FILE>>(photo_finish)
        .await?;
    let photo_finish = cvd_operator.recv::<Loan<PHOTO_FINISH_FILE>>().await?;
    // The existing Sensor37 owns actual21; enter37 once before its real receipt.
    let mut sensor = rv.enter(session, &sensor_p)?;
    let pattern_monitor = rv.enter(session, &monitor_p)?;
    photo_metadata
        .send::<Loan<MONITOR>>(pattern_monitor)
        .await?;
    let pattern_monitor = sensor.recv::<Loan<MONITOR>>().await?;
    let photo_finish_data = rv.enter(session, &photo_finish_data_p)?;
    photo_metadata
        .send::<Loan<PHOTO_FINISH_DATA>>(photo_finish_data)
        .await?;
    let photo_finish_data = cvd_operator.recv::<Loan<PHOTO_FINISH_DATA>>().await?;
    let pattern_ready_endpoint = rv.enter(session, &pattern_ready_file_p)?;
    photo_metadata
        .send::<Loan<PATTERN_READY_FILE>>(pattern_ready_endpoint)
        .await?;
    let pattern_ready_endpoint = cvd_operator.recv::<Loan<PATTERN_READY_FILE>>().await?;
    let dose_endpoint = rv.enter(session, &dose_result_file_p)?;
    photo_metadata
        .send::<Loan<DOSE_RESULT_FILE>>(dose_endpoint)
        .await?;
    let dose_endpoint = cvd_operator.recv::<Loan<DOSE_RESULT_FILE>>().await?;
    let profile_endpoint = rv.enter(session, &profile_result_file_p)?;
    photo_metadata
        .send::<Loan<PROFILE_RESULT_FILE>>(profile_endpoint)
        .await?;
    let profile_endpoint = cvd_operator.recv::<Loan<PROFILE_RESULT_FILE>>().await?;
    let dose_result_data = rv.enter(session, &dose_result_data_p)?;
    photo_metadata
        .send::<Loan<DOSE_RESULT_DATA>>(dose_result_data)
        .await?;
    let dose_result_data = cvd_operator.recv::<Loan<DOSE_RESULT_DATA>>().await?;
    let profile_result_data = rv.enter(session, &profile_result_data_p)?;
    photo_metadata
        .send::<Loan<PROFILE_RESULT_DATA>>(profile_result_data)
        .await?;
    let profile_result_data = cvd_operator.recv::<Loan<PROFILE_RESULT_DATA>>().await?;

    let deposition_inbox = rv.enter(session, &dep_file_p)?;
    cvd_metadata
        .send::<Loan<DEP_INBOX>>(deposition_inbox)
        .await?;
    let deposition_inbox = cvd_stage.recv::<Loan<DEP_INBOX>>().await?;
    let rate_probe = rv.enter(session, &probe_p)?;
    sensor.send::<Loan<PROBE>>(rate_probe).await?;
    let rate_probe = cvd_stage.recv::<Loan<PROBE>>().await?;

    let mut operator = rv.enter(session, &operator_p)?;
    let mut power = rv.enter(session, &power_p)?;
    let rie = rv.enter(session, &rie_p)?;
    power.send::<Loan<RIE>>(rie).await?;
    let mut rie = cvd_operator.recv::<Loan<RIE>>().await?;
    let plasma = rv.enter(session, &plasma_p)?;
    operator.send::<Loan<PLASMA_INPUT>>(plasma).await?;
    let plasma = cvd_operator.recv::<Loan<PLASMA_INPUT>>().await?;
    let etcher = rv.enter(session, &etch_resident_p)?;
    power.send::<Loan<ETCH_RESIDENT>>(etcher).await?;
    let etcher = cvd_operator.recv::<Loan<ETCH_RESIDENT>>().await?;
    operator.send::<Loan<ETCH_POWER>>(power).await?;
    let power = cvd_operator.recv::<Loan<ETCH_POWER>>().await?;
    let mut pattern_metadata = rv.enter(session, &pattern_files_p)?;
    let pattern_check = rv.enter(session, &pattern_check_p)?;
    pattern_metadata
        .send::<Loan<PATTERN_CHECK>>(pattern_check)
        .await?;
    let pattern_check = cvd_operator.recv::<Loan<PATTERN_CHECK>>().await?;
    let monitor_input = rv.enter(session, &input_p)?;
    sensor.send::<Loan<MONITOR_INPUT>>(monitor_input).await?;
    let mut monitor_input = cvd_operator.recv::<Loan<MONITOR_INPUT>>().await?;
    let mut measure_metadata = rv.enter(session, &measure_meta_p)?;
    let measure_inbox = rv.enter(session, &measure_file_p)?;
    measure_metadata
        .send::<Loan<MEASURE_FILE>>(measure_inbox)
        .await?;
    let measure_inbox = measurer.recv::<Loan<MEASURE_FILE>>().await?;
    let mut control_metadata = rv.enter(session, &control_meta_p)?;
    let control_inbox = rv.enter(session, &control_file_p)?;
    control_metadata
        .send::<Loan<CONTROL_FILE>>(control_inbox)
        .await?;
    let control_inbox = cvd_operator.recv::<Loan<CONTROL_FILE>>().await?;
    let chamber = rv.enter(session, &wafer_p)?;
    operator.send::<Loan<PATTERN_WAFER>>(chamber).await?;
    let chamber = rie.recv::<Loan<PATTERN_WAFER>>().await?;

    let film_readout = rv.enter(session, &film_measure_file_p)?;
    measure_metadata
        .send::<Loan<FILM_MEASURE_FILE>>(film_readout)
        .await?;
    let film_readout = cvd_operator.recv::<Loan<FILM_MEASURE_FILE>>().await?;

    let mut reference_metadata = rv.enter(session, &reference_file_data_p)?;
    let reference_inbox = rv.enter(session, &reference_file_p)?;
    reference_metadata
        .send::<Loan<REFERENCE_FILE>>(reference_inbox)
        .await?;
    let reference_inbox = cvd_operator.recv::<Loan<REFERENCE_FILE>>().await?;
    let mut final_cd_metadata = rv.enter(session, &final_cd_file_data_p)?;
    let final_cd_inbox = rv.enter(session, &final_cd_file_p)?;
    final_cd_metadata
        .send::<Loan<FINAL_CD_FILE>>(final_cd_inbox)
        .await?;
    let final_cd_inbox = cvd_operator.recv::<Loan<FINAL_CD_FILE>>().await?;
    let mut thickness_metadata = rv.enter(session, &thickness_file_data_p)?;
    let thickness_inbox = rv.enter(session, &thickness_file_p)?;
    thickness_metadata
        .send::<Loan<THICKNESS_FILE>>(thickness_inbox)
        .await?;
    let thickness_inbox = cvd_operator.recv::<Loan<THICKNESS_FILE>>().await?;
    let mut etch_metadata = rv.enter(session, &etch_metadata_p)?;
    let etch_inbox = rv.enter(session, &etch_file_p)?;
    etch_metadata.send::<Loan<ETCH_INBOX>>(etch_inbox).await?;
    let etch_inbox = cvd_operator.recv::<Loan<ETCH_INBOX>>().await?;
    let mut calibration_data = rv.enter(session, &etch_calibration_data_p)?;
    let calibration_file = rv.enter(session, &etch_calibration_p)?;
    calibration_data
        .send::<Loan<ETCH_CALIBRATION_FILE>>(calibration_file)
        .await?;
    let calibration_file = cvd_operator.recv::<Loan<ETCH_CALIBRATION_FILE>>().await?;
    let mut etch_measure_metadata = rv.enter(session, &etch_measure_meta_p)?;
    let etch_measure_endpoint = rv.enter(session, &etch_measure_file_p)?;
    etch_measure_metadata
        .send::<Loan<ETCH_MEASURE_FILE>>(etch_measure_endpoint)
        .await?;
    let etch_measure_endpoint = cvd_operator.recv::<Loan<ETCH_MEASURE_FILE>>().await?;
    let mut integration_metadata = rv.enter(session, &integration_meta_p)?;
    let wafer_inbox = rv.enter(session, &integration_file_p)?;
    integration_metadata
        .send::<Loan<WAFER>>(wafer_inbox)
        .await?;
    let wafer_inbox = cvd_operator.recv::<Loan<WAFER>>().await?;
    let meter_instrument = rv.enter(session, &meter_p)?;
    sensor.send::<Loan<METER>>(meter_instrument).await?;
    let meter_instrument = monitor_input.recv::<Loan<METER>>().await?;

    let grown_data = rv.enter(session, &grown_data_p)?;
    photo_metadata.send::<Loan<GROWN_DATA>>(grown_data).await?;
    let grown_data = cvd_operator.recv::<Loan<GROWN_DATA>>().await?;
    let alignment_data = rv.enter(session, &alignment_data_p)?;
    photo_metadata
        .send::<Loan<ALIGNMENT_DATA>>(alignment_data)
        .await?;
    let alignment_data = dose_monitor.recv::<Loan<ALIGNMENT_DATA>>().await?;
    let exposure_result_data = rv.enter(session, &exposure_result_data_p)?;
    photo_metadata
        .send::<Loan<EXPOSURE_RESULT_DATA>>(exposure_result_data)
        .await?;
    let exposure_result_data = cvd_operator.recv::<Loan<EXPOSURE_RESULT_DATA>>().await?;
    let film_growth_data = rv.enter(session, &film_growth_data_p)?;
    photo_metadata
        .send::<Loan<FILM_GROWTH_DATA>>(film_growth_data)
        .await?;
    let mut film_growth_data = metrology.recv::<Loan<FILM_GROWTH_DATA>>().await?;
    let film_result_data = rv.enter(session, &film_result_data_p)?;
    photo_metadata
        .send::<Loan<FILM_RESULT_DATA>>(film_result_data)
        .await?;
    let film_result_data = metrology.recv::<Loan<FILM_RESULT_DATA>>().await?;
    let film_result_producer = rv.enter(session, &film_result_producer_p)?;
    photo_metadata
        .send::<Loan<FILM_RESULT_PRODUCER>>(film_result_producer)
        .await?;
    let mut film_result_producer = metrology.recv::<Loan<FILM_RESULT_PRODUCER>>().await?;

    // Real DATA66 was received by actor49 in the actual bootstrap above.
    let files = [
        (b"service/run_stepper_exposure".as_slice(), 4u8),
        (b"service/check_monitoring/exposure_dose", 5),
        (b"service/run_etch_process/read_etch_profile_sensors", 6),
        (b"service/run_etch_process/pattern_transfer_etch", 7),
        (b"service/check_monitoring/etch_endpoint", 8),
        (b"service/process_validation", 10),
        (b"service/lot_disposition", 11),
        (b"service/run_metrology_measurement/cd_measurement", 12),
    ]
    .map(|(path, fd)| {
        ChoreoFsObject::read_write(
            path,
            ObjectId(fd.into()),
            FdSpec::new(fd, 66),
            b"",
            FdBinding {
                read: Some(FdReadRow::Base),
                write: Some(FdWriteRow::Object),
                readdir: None,
            },
        )
    });

    let ready = ChoreoFsObject::writable(
        b"service/fab_ready",
        ObjectId(9),
        FdSpec::new(9, 64),
        FdBinding::write(FdWriteRow::Object),
    );
    let files = [
        files[0], files[1], files[2], files[3], files[4], ready, files[5], files[6], files[7],
    ];
    let deposition_files = [
        (b"service/run_deposition".as_slice(), 4u8),
        (b"service/check_monitoring/deposition_rate", 5),
        (b"service/run_stepper_exposure/read_alignment_sensors", 6),
        (b"service/process_validation", 8),
        (b"service/lot_disposition", 9),
        (
            b"service/run_metrology_measurement/thickness_verification",
            10,
        ),
        (b"service/run_stepper_exposure/read_reference_datum", 11),
    ]
    .map(|(path, fd)| {
        ChoreoFsObject::read_write(
            path,
            ObjectId(fd.into()),
            FdSpec::new(fd, 66),
            b"",
            FdBinding {
                read: Some(FdReadRow::Base),
                write: Some(FdWriteRow::Object),
                readdir: None,
            },
        )
    });
    let deposition_files = [
        deposition_files[0],
        deposition_files[1],
        deposition_files[2],
        ChoreoFsObject::writable(
            b"service/fab_ready",
            ObjectId(7),
            FdSpec::new(7, 64),
            FdBinding::write(FdWriteRow::Object),
        ),
        deposition_files[3],
        deposition_files[4],
        deposition_files[5],
        deposition_files[6],
    ];
    let [
        etch_load,
        etch_rate,
        stress,
        etch_validation,
        etch_disposition,
    ] = [
        (b"service/run_etch_process".as_slice(), 4u8),
        (b"service/check_monitoring/etch_rate", 5),
        (b"service/run_deposition/read_film_stress_sensors", 6),
        (b"service/process_validation", 8),
        (b"service/lot_disposition", 9),
    ]
    .map(|(path, fd)| {
        ChoreoFsObject::read_write(
            path,
            ObjectId(fd.into()),
            FdSpec::new(fd, 66),
            b"",
            FdBinding {
                read: Some(FdReadRow::Base),
                write: Some(FdWriteRow::Object),
                readdir: None,
            },
        )
    });
    let etcher_files = [
        etch_load,
        etch_rate,
        stress,
        ChoreoFsObject::writable(
            b"service/fab_ready",
            ObjectId(7),
            FdSpec::new(7, 64),
            FdBinding::write(FdWriteRow::Object),
        ),
        etch_validation,
        etch_disposition,
    ];
    let measure_files = [
        ChoreoFsObject::readable(
            b"service/pattern_ready",
            ObjectId(4),
            FdSpec::new(4, 2),
            b"",
            FdBinding::read(FdReadRow::Base),
        ),
        ChoreoFsObject::read_write(
            b"service/run_metrology_measurement/cd_measurement",
            ObjectId(5),
            FdSpec::new(5, 66),
            b"",
            FdBinding {
                read: Some(FdReadRow::Base),
                write: Some(FdWriteRow::Object),
                readdir: None,
            },
        ),
        ChoreoFsObject::writable(
            b"service/send_pattern_report",
            ObjectId(6),
            FdSpec::new(6, 64),
            FdBinding::write(FdWriteRow::Object),
        ),
        ChoreoFsObject::readable(
            b"service/film_ready",
            ObjectId(7),
            FdSpec::new(7, 2),
            b"",
            FdBinding::read(FdReadRow::Base),
        ),
        ChoreoFsObject::read_write(
            b"service/run_metrology_measurement/thickness_measurement",
            ObjectId(8),
            FdSpec::new(8, 66),
            b"",
            FdBinding {
                read: Some(FdReadRow::Base),
                write: Some(FdWriteRow::Object),
                readdir: None,
            },
        ),
        ChoreoFsObject::writable(
            b"service/send_film_report",
            ObjectId(9),
            FdSpec::new(9, 64),
            FdBinding::write(FdWriteRow::Object),
        ),
    ];
    let profile_files = [
        ChoreoFsObject::readable(
            b"service/etch_ready",
            ObjectId(10),
            FdSpec::new(10, 2),
            b"",
            FdBinding::read(FdReadRow::Base),
        ),
        ChoreoFsObject::read_write(
            b"service/run_metrology_measurement/profile_measurement",
            ObjectId(11),
            FdSpec::new(11, 66),
            b"",
            FdBinding {
                read: Some(FdReadRow::Base),
                write: Some(FdWriteRow::Object),
                readdir: None,
            },
        ),
        ChoreoFsObject::writable(
            b"service/send_etch_report",
            ObjectId(12),
            FdSpec::new(12, 64),
            FdBinding::write(FdWriteRow::Object),
        ),
    ];
    let report_files = [
        ChoreoFsObject::readable(
            b"service/pattern_report",
            ObjectId(4),
            FdSpec::new(4, 2),
            b"",
            FdBinding::read(FdReadRow::Base),
        ),
        ChoreoFsObject::read_write(
            b"service/film_report",
            ObjectId(5),
            FdSpec::new(5, 66),
            b"",
            FdBinding {
                read: Some(FdReadRow::Base),
                write: Some(FdWriteRow::Object),
                readdir: None,
            },
        ),
        ChoreoFsObject::read_write(
            b"service/etch_report",
            ObjectId(6),
            FdSpec::new(6, 66),
            b"",
            FdBinding {
                read: Some(FdReadRow::Base),
                write: Some(FdWriteRow::Object),
                readdir: None,
            },
        ),
        ChoreoFsObject::read_write(
            b"service/check_monitoring/cross_reference",
            ObjectId(7),
            FdSpec::new(7, 66),
            b"",
            FdBinding {
                read: Some(FdReadRow::Base),
                write: Some(FdWriteRow::Object),
                readdir: None,
            },
        ),
        ChoreoFsObject::read_write(
            b"service/all_validated",
            ObjectId(8),
            FdSpec::new(8, 66),
            b"",
            FdBinding {
                read: Some(FdReadRow::Base),
                write: Some(FdWriteRow::Object),
                readdir: None,
            },
        ),
    ];
    let integration_files = [
        (b"service/all_validated".as_slice(), 4u8),
        (b"service/run_stepper_exposure/overlay_alignment", 5),
        (b"service/run_metrology_measurement/overlay_alignment", 6),
        (b"service/run_deposition/film_integrity_check", 7),
        (b"service/run_etch_process/etch_uniformity_check", 8),
        (b"service/lot_disposition", 9),
    ]
    .map(|(path, fd)| {
        ChoreoFsObject::read_write(
            path,
            ObjectId(fd.into()),
            FdSpec::new(fd, 66),
            b"",
            FdBinding {
                read: Some(FdReadRow::Base),
                write: Some(FdWriteRow::Object),
                readdir: None,
            },
        )
    });

    let [
        exposure_file,
        dose_file,
        profile_file,
        pattern_file,
        inspection_file,
        ready_file,
        validation_file,
        disposition_file,
        final_cd_file,
    ] = files;
    let [
        etch_load,
        etch_rate,
        stress_reading,
        etch_ready,
        etch_validation,
        etch_disposition,
    ] = etcher_files;
    let module = module.as_slice();
    let actual_exposure_data = &actual_exposure_data;
    let actual_exposure_publication = &actual_exposure_publication;
    let actual_pattern_outcome = &actual_pattern_outcome;
    let actual_alignment_data = &actual_alignment_data;
    let actual_rate_data = &actual_rate_data;
    let actual_growth_data = &actual_growth_data;
    let actual_material_data = &actual_material_data;
    let actual_deposition_input = &actual_deposition_input;
    let actual_etch_load = &actual_etch_load;
    let actual_pattern_material = &actual_pattern_material;
    let actual_film_measurement = &actual_film_measurement;
    let actual_published_validation = &actual_published_validation;
    let actual_withdrawal_data = &actual_withdrawal_data;
    let effects = &effects;
    let all_work = async {
        let vm = rv.enter(session, &vm_p)?;
        let depositor = rv.enter(session, &dep_p)?;
        let etch_guest = rv.enter(session, &etcher_p)?;
        let controller = rv.enter(session, &controller_p)?;
        let engineer = rv.enter(session, &integration_p)?;

        // These slots own actual values/futures. They are not completion flags.
        // They outlive the borrowed32 service so the same35 can be handed back after
        // the independently checked original all_work terminal cut.
        let mut cvd_probe = Some(rate_probe);
        let mut cvd_growth_reply: Option<choreofix::shell::imp::bus::Reply<'_>> = None;
        let mut cvd_rate_request: Option<
            ResourceReceipt<'static, InstrumentRequest<DEPOSITION_RATE>>,
        > = None;
        let mut cvd_rate_reply: Option<choreofix::shell::imp::bus::Reply<'_>> = None;
        let mut cvd_rate_result: Option<serde_json::Value> = None;
        let mut cvd_integrity_reply: Option<choreofix::shell::imp::bus::Reply<'_>> = None;

        // Kept outside the coarse nonPOWER join. This future borrows the actual32
        // and the actual-future/value slots. The original all_work terminal cut must
        // be proved before its final idle receive may be cancelled for handbacks.

        let cvd_service = async {
            let mut cvd_grown: Option<Vec<u8>> = None;
            let mut cvd_alignment: Option<Vec<u8>> = None;
            let mut cvd_integrity_request: Option<
                ResourceReceipt<'static, InstrumentRequest<FILM_INTEGRITY>>,
            > = None;
            let actual_deposition_status = loop {
                let (growth_result, rate_result, integrity_result, mut probe_branch, incoming) =
                    hibana_runtime::race(
                        async {
                            let value = match cvd_growth_reply.as_mut() {
                                Some(reply) => reply.await,
                                None => core::future::pending().await,
                            };
                            Ok::<_, ShellError>((Some(value), None, None, None, None))
                        },
                        hibana_runtime::race(
                            async {
                                let value = match cvd_rate_reply.as_mut() {
                                    Some(reply) => reply.await,
                                    None => core::future::pending().await,
                                };
                                Ok::<_, ShellError>((None, Some(value), None, None, None))
                            },
                            hibana_runtime::race(
                                async {
                                    let value = match cvd_integrity_reply.as_mut() {
                                        Some(reply) => reply.await,
                                        None => core::future::pending().await,
                                    };
                                    Ok::<_, ShellError>((None, None, Some(value), None, None))
                                },
                                hibana_runtime::race(
                                    async {
                                        match cvd_probe.as_mut() {
                                            Some(probe) if cvd_rate_request.is_some() => {
                                                Ok::<_, ShellError>((
                                                    None,
                                                    None,
                                                    None,
                                                    Some(probe.offer_incoming().await?),
                                                    None,
                                                ))
                                            }
                                            _ => core::future::pending().await,
                                        }
                                    },
                                    async {
                                        Ok::<_, ShellError>((
                                            None,
                                            None,
                                            None,
                                            None,
                                            Some(cvd_stage.offer_incoming().await?),
                                        ))
                                    },
                                ),
                            ),
                        ),
                    )
                    .await?;
                if probe_branch.is_some() {
                    let next = probe_branch
                        .take()
                        .ok_or_else(|| ShellError::message("missing actual Probe35 branch"))?;
                    drop(probe_branch);
                    drop(incoming);
                    if !next.is::<SensorPermit<DEPOSITION_RATE>>() {
                        return Err(ShellError::message(
                            "unexpected typed actual Probe35 operation",
                        ));
                    }
                    let permit = next.recv::<SensorPermit<DEPOSITION_RATE>>().await?;
                    let request = cvd_rate_request.take().ok_or_else(|| {
                        ShellError::message("actual Rate permit has no retained request")
                    })?;
                    if cvd_rate_reply
                        .replace(effects.submit_resources([request, permit.into()])?)
                        .is_some()
                    {
                        return Err(ShellError::message("duplicate actual Rate physical reply"));
                    }
                    continue;
                }
                drop(probe_branch);
                if let Some(value) = growth_result {
                    // In this arm there is no selected branch. Ending the None
                    // branch slot releases its conservative Rust borrow for typed194.
                    drop(incoming);
                    drop(cvd_growth_reply.take());
                    let bytes = encode(&value)?;
                    cvd_stage
                        .send::<GrowthCompletion>(&bytes.as_slice())
                        .await?;
                    cvd_grown = Some(bytes);
                    continue;
                }
                if let Some(value) = rate_result {
                    drop(incoming);
                    drop(cvd_rate_reply.take());
                    if cvd_rate_result.replace(value).is_some() {
                        return Err(ShellError::message("duplicate actual Rate result"));
                    }
                    let value = cvd_rate_result.as_ref().ok_or_else(|| {
                        ShellError::message("missing actual Rate physical result")
                    })?;
                    let bytes = encode(value)?;
                    let probe = cvd_probe.as_mut().ok_or_else(|| {
                        ShellError::message("actual Rate result lost its Probe35")
                    })?;
                    if value["success"] == true {
                        probe
                            .send::<RatePassed>(&ReviewReply::from_bytes(&bytes)?)
                            .await?;
                    } else {
                        probe
                            .send::<RateFailed>(&ReviewReply::from_bytes(&bytes)?)
                            .await?;
                    }
                    let value = cvd_rate_result.take().ok_or_else(|| {
                        ShellError::message("actual Rate outcome lost its physical result")
                    })?;
                    actual_rate_data.set(Some(value));
                    cvd_stage.send::<RateResult>(&bytes.as_slice()).await?;
                    continue;
                }
                if let Some(value) = integrity_result {
                    drop(incoming);
                    drop(cvd_integrity_reply.take());
                    let bytes = encode(&value)?;
                    cvd_stage.send::<FilmInspection>(&bytes.as_slice()).await?;
                    continue;
                }
                let next =
                    incoming.ok_or_else(|| ShellError::message("missing actual CVD operation"))?;
                match next.label() {
                    Growth::LOGICAL_LABEL => {
                        let received = next.recv::<Growth>().await?;
                        actual_deposition_input.set(Some(decode(received.as_bytes())?));
                        let request = ResourceReceipt::retain(received);
                        if cvd_growth_reply.is_some() {
                            return Err(ShellError::message(
                                "next G committed before the original visit's actual194",
                            ));
                        }
                        //194 now belongs to this same original G visit. Its required
                        // publication precedes the next original G occurrence.
                        cvd_growth_reply = Some(effects.submit_resources([request])?);
                    }
                    Rate::LOGICAL_LABEL => {
                        let received = next.recv::<Rate>().await?;
                        actual_deposition_input.set(Some(decode(received.as_bytes())?));
                        if cvd_rate_request.is_some()
                            || cvd_rate_reply.is_some()
                            || cvd_rate_result.is_some()
                        {
                            return Err(ShellError::message(
                                "duplicate unfinished actual Probe35 work",
                            ));
                        }
                        cvd_rate_request = Some(ResourceReceipt::retain(received));
                        let request = cvd_rate_request.as_ref().ok_or_else(|| {
                            ShellError::message("missing actual retained Rate request")
                        })?;
                        let args =
                            InstrumentRequest::<DEPOSITION_RATE>::try_from(request.as_bytes())?;
                        let probe = cvd_probe.as_mut().ok_or_else(|| {
                            ShellError::message("actual Rate has no owned Probe35")
                        })?;
                        probe.send::<Rate>(&args).await?;
                    }
                    ReadAlignment::LOGICAL_LABEL => {
                        let received = next.recv::<ReadAlignment>().await?;
                        actual_deposition_input.set(Some(decode(received.as_bytes())?));
                        let args = InstrumentRequest::<DEPOSITOR_ALIGNMENT>::try_from(
                            received.as_bytes(),
                        )?;
                        if cvd_rate_request.is_some()
                            || cvd_rate_reply.is_some()
                            || cvd_rate_result.is_some()
                        {
                            return Err(ShellError::message(
                                "actual A precedes its actual Probe35 completion",
                            ));
                        }
                        let probe = cvd_probe.as_mut().ok_or_else(|| {
                            ShellError::message("actual A precedes its actual Probe35 completion")
                        })?;
                        probe.send::<FileExit>(&0).await?;
                        cvd_stage.send::<ReadAlignment>(&args).await?;
                    }
                    AlignmentPassed::LOGICAL_LABEL => {
                        let bytes = next.recv::<AlignmentPassed>().await?.to_vec();
                        actual_alignment_data.set(Some(decode(&bytes)?));
                        cvd_alignment = Some(bytes);
                    }
                    AlignmentFailed::LOGICAL_LABEL => {
                        let bytes = next.recv::<AlignmentFailed>().await?.to_vec();
                        actual_alignment_data.set(Some(decode(&bytes)?));
                        cvd_alignment = Some(bytes);
                    }
                    ReleaseFilm::LOGICAL_LABEL => {
                        let received = next.recv::<ReleaseFilm>().await?;
                        actual_deposition_input.set(Some(decode(received.as_bytes())?));
                        let bytes = cvd_alignment.as_ref().ok_or_else(|| {
                            ShellError::message("actual F has no real alignment result")
                        })?;
                        cvd_stage
                            .send::<AlignmentPassed>(&ReviewReply::from_bytes(bytes)?)
                            .await?;
                    }
                    Exit::LOGICAL_LABEL => {
                        let status = next.recv::<Exit>().await?;
                        actual_deposition_input.set(Some(serde_json::json!(status)));
                        // Original244 is forwarded once, following this actual Exit.
                        // The1528 source alternative omits a duplicate partial-G Exit.
                        cvd_stage.send::<ProbeInputClosed>(&status).await?;
                        if cvd_rate_request.is_some()
                            || cvd_rate_reply.is_some()
                            || cvd_rate_result.is_some()
                        {
                            return Err(ShellError::message(
                                "actual244 precedes the actual Probe35 return",
                            ));
                        }
                        let probe = cvd_probe.as_mut().ok_or_else(|| {
                            ShellError::message("actual244 precedes the actual Probe35 return")
                        })?;
                        let closed = probe.recv::<ProbeInputClosed>().await?;
                        probe.send::<ProbeInputClosed>(&closed).await?;
                        break status;
                    }

                    Stress::LOGICAL_LABEL => {
                        let request = next.recv::<Stress>().await?;
                        let args = InstrumentRequest::<FILM_STRESS>::try_from(request.as_bytes())?;
                        cvd_stage.send::<ChamberPermit<FILM_STRESS>>(&args).await?;
                    }
                    StressPassed::LOGICAL_LABEL => {
                        next.recv::<StressPassed>().await?;
                    }
                    StressFailed::LOGICAL_LABEL => {
                        next.recv::<StressFailed>().await?;
                    }
                    EtcherStressClosed::LOGICAL_LABEL => {
                        next.recv::<EtcherStressClosed>().await?;
                    }
                    ReferenceChecksClosed::LOGICAL_LABEL => {
                        next.recv::<ReferenceChecksClosed>().await?;
                    }
                    FilmIntegrity::LOGICAL_LABEL => {
                        if let Some(request) = cvd_integrity_request.take() {
                            // This is the actual second receive after FilmOverlayReceipt,
                            // not a fabricated permission or a repeated first request.
                            let permission = next.recv::<FilmIntegrity>().await?;
                            if cvd_integrity_reply.is_some() {
                                return Err(ShellError::message(
                                    "overlapping actual FilmIntegrity reply",
                                ));
                            }
                            cvd_integrity_reply =
                                Some(effects.submit_resources([request, permission.into()])?);
                        } else {
                            let request =
                                ResourceReceipt::retain(next.recv::<FilmIntegrity>().await?);
                            let args =
                                InstrumentRequest::<FILM_INTEGRITY>::try_from(request.as_bytes())?;
                            cvd_stage.send::<FilmIntegrity>(&args).await?;
                            cvd_integrity_request = Some(request);
                        }
                    }
                    FilmOverlayReceipt::LOGICAL_LABEL => {
                        next.recv::<FilmOverlayReceipt>().await?;
                    }
                    FilmOverlayMissing::LOGICAL_LABEL => {
                        let bytes = next.recv::<FilmOverlayMissing>().await?.to_vec();
                        let _request = cvd_integrity_request.take().ok_or_else(|| {
                            ShellError::message(
                                "FilmOverlayMissing has no actual FilmIntegrity request",
                            )
                        })?;
                        cvd_stage.send::<FilmInspection>(&bytes.as_slice()).await?;
                    }

                    label => {
                        return Err(ShellError::message(format!(
                            "unexpected direct CVD32 operation {label}"
                        )));
                    }
                }
            };
            // Retain the one genuine received status. The original source chooses
            // among its existing outputs. In particular partial G requires61 before
            //243, while zero-G has no61. No local EOF phase or completion flag is used.
            // The same real Growth/Rate/Integrity futures remain driven throughout.
            loop {
                // This selection depends only on the actual current physical Reply
                // and its real result bytes. The previous G result remains data, but
                // cannot be offered as61 while a newer actual G Reply is pending.
                let include_grown = cvd_growth_reply.is_none() && cvd_grown.is_some();
                let actual_input = async {
                    if include_grown {
                        cvd_stage
                            .offer_with_send::<(
                                AlignmentInputClosed,
                                GrownClosed,
                                AlignmentResultClosed,
                                FilmUnreleased,
                                FilmClosed,
                                Grown,
                            )>()
                            .await
                    } else {
                        cvd_stage
                            .offer_with_send::<(
                                AlignmentInputClosed,
                                GrownClosed,
                                AlignmentResultClosed,
                                FilmUnreleased,
                                FilmClosed,
                            )>()
                            .await
                    }
                };

                let (growth_result, rate_result, integrity_result, mut probe_branch, incoming) =
                    hibana_runtime::race(
                        async {
                            let value = match cvd_growth_reply.as_mut() {
                                Some(reply) => reply.await,
                                None => core::future::pending().await,
                            };
                            Ok::<_, ShellError>((Some(value), None, None, None, None))
                        },
                        hibana_runtime::race(
                            async {
                                let value = match cvd_rate_reply.as_mut() {
                                    Some(reply) => reply.await,
                                    None => core::future::pending().await,
                                };
                                Ok::<_, ShellError>((None, Some(value), None, None, None))
                            },
                            hibana_runtime::race(
                                async {
                                    let value = match cvd_integrity_reply.as_mut() {
                                        Some(reply) => reply.await,
                                        None => core::future::pending().await,
                                    };
                                    Ok::<_, ShellError>((None, None, Some(value), None, None))
                                },
                                hibana_runtime::race(
                                    async {
                                        match cvd_probe.as_mut() {
                                            Some(probe) if cvd_rate_request.is_some() => {
                                                Ok::<_, ShellError>((
                                                    None,
                                                    None,
                                                    None,
                                                    Some(probe.offer_incoming().await?),
                                                    None,
                                                ))
                                            }
                                            _ => core::future::pending().await,
                                        }
                                    },
                                    async {
                                        Ok::<_, ShellError>((
                                            None,
                                            None,
                                            None,
                                            None,
                                            Some(actual_input.await?),
                                        ))
                                    },
                                ),
                            ),
                        ),
                    )
                    .await?;
                if probe_branch.is_some() {
                    let next = probe_branch
                        .take()
                        .ok_or_else(|| ShellError::message("missing actual Probe35 branch"))?;
                    drop(probe_branch);
                    drop(incoming);
                    if !next.is::<SensorPermit<DEPOSITION_RATE>>() {
                        return Err(ShellError::message(
                            "unexpected typed actual Probe35 operation",
                        ));
                    }
                    let permit = next.recv::<SensorPermit<DEPOSITION_RATE>>().await?;
                    let request = cvd_rate_request.take().ok_or_else(|| {
                        ShellError::message("actual Rate permit has no retained request")
                    })?;
                    if cvd_rate_reply
                        .replace(effects.submit_resources([request, permit.into()])?)
                        .is_some()
                    {
                        return Err(ShellError::message("duplicate actual Rate physical reply"));
                    }
                    continue;
                }
                drop(probe_branch);
                if let Some(value) = growth_result {
                    // In this arm there is no selected branch. Ending the None
                    // branch slot releases its conservative Rust borrow for typed194.
                    drop(incoming);
                    drop(cvd_growth_reply.take());
                    let bytes = encode(&value)?;
                    cvd_stage
                        .send::<GrowthCompletion>(&bytes.as_slice())
                        .await?;
                    cvd_grown = Some(bytes);
                    continue;
                }
                if let Some(value) = rate_result {
                    drop(incoming);
                    drop(cvd_rate_reply.take());
                    if cvd_rate_result.replace(value).is_some() {
                        return Err(ShellError::message("duplicate actual Rate result"));
                    }
                    let value = cvd_rate_result.as_ref().ok_or_else(|| {
                        ShellError::message("missing actual Rate physical result")
                    })?;
                    let bytes = encode(value)?;
                    let probe = cvd_probe.as_mut().ok_or_else(|| {
                        ShellError::message("actual Rate result lost its Probe35")
                    })?;
                    if value["success"] == true {
                        probe
                            .send::<RatePassed>(&ReviewReply::from_bytes(&bytes)?)
                            .await?;
                    } else {
                        probe
                            .send::<RateFailed>(&ReviewReply::from_bytes(&bytes)?)
                            .await?;
                    }
                    let value = cvd_rate_result.take().ok_or_else(|| {
                        ShellError::message("actual Rate outcome lost its physical result")
                    })?;
                    actual_rate_data.set(Some(value));
                    cvd_stage.send::<RateResult>(&bytes.as_slice()).await?;
                    continue;
                }
                if let Some(value) = integrity_result {
                    drop(incoming);
                    drop(cvd_integrity_reply.take());
                    let bytes = encode(&value)?;
                    cvd_stage.send::<FilmInspection>(&bytes.as_slice()).await?;
                    continue;
                }
                let next =
                    incoming.ok_or_else(|| ShellError::message("missing actual CVD operation"))?;
                match next.label() {
                    Stress::LOGICAL_LABEL => {
                        let request = next.recv::<Stress>().await?;
                        let args = InstrumentRequest::<FILM_STRESS>::try_from(request.as_bytes())?;
                        cvd_stage.send::<ChamberPermit<FILM_STRESS>>(&args).await?;
                    }
                    StressPassed::LOGICAL_LABEL => {
                        next.recv::<StressPassed>().await?;
                    }
                    StressFailed::LOGICAL_LABEL => {
                        next.recv::<StressFailed>().await?;
                    }
                    EtcherStressClosed::LOGICAL_LABEL => {
                        next.recv::<EtcherStressClosed>().await?;
                    }
                    ReferenceChecksClosed::LOGICAL_LABEL => {
                        next.recv::<ReferenceChecksClosed>().await?;
                    }
                    FilmIntegrity::LOGICAL_LABEL => {
                        if let Some(request) = cvd_integrity_request.take() {
                            // This is the actual second receive after FilmOverlayReceipt,
                            // not a fabricated permission or a repeated first request.
                            let permission = next.recv::<FilmIntegrity>().await?;
                            if cvd_integrity_reply.is_some() {
                                return Err(ShellError::message(
                                    "overlapping actual FilmIntegrity reply",
                                ));
                            }
                            cvd_integrity_reply =
                                Some(effects.submit_resources([request, permission.into()])?);
                        } else {
                            let request =
                                ResourceReceipt::retain(next.recv::<FilmIntegrity>().await?);
                            let args =
                                InstrumentRequest::<FILM_INTEGRITY>::try_from(request.as_bytes())?;
                            cvd_stage.send::<FilmIntegrity>(&args).await?;
                            cvd_integrity_request = Some(request);
                        }
                    }
                    FilmOverlayReceipt::LOGICAL_LABEL => {
                        next.recv::<FilmOverlayReceipt>().await?;
                    }
                    FilmOverlayMissing::LOGICAL_LABEL => {
                        let bytes = next.recv::<FilmOverlayMissing>().await?.to_vec();
                        let _request = cvd_integrity_request.take().ok_or_else(|| {
                            ShellError::message(
                                "FilmOverlayMissing has no actual FilmIntegrity request",
                            )
                        })?;
                        cvd_stage.send::<FilmInspection>(&bytes.as_slice()).await?;
                    }

                    GrownClosed::LOGICAL_LABEL => {
                        if cvd_growth_reply.is_some() {
                            return Err(ShellError::message(
                                "producer192 precedes its actual G publication",
                            ));
                        }
                        next.send::<GrownClosed>(&actual_deposition_status).await?;
                    }
                    AlignmentInputClosed::LOGICAL_LABEL => {
                        next.send::<AlignmentInputClosed>(&actual_deposition_status)
                            .await?;
                    }
                    AlignmentResultClosed::LOGICAL_LABEL => {
                        next.send::<AlignmentResultClosed>(&actual_deposition_status)
                            .await?;
                    }
                    Grown::LOGICAL_LABEL => {
                        if cvd_growth_reply.is_some() {
                            return Err(ShellError::message(
                                "partial-G61 selected before its actual current reply",
                            ));
                        }
                        let bytes = cvd_grown.as_ref().ok_or_else(|| {
                            ShellError::message("partial-G61 has no actual current Growth result")
                        })?;
                        next.send::<Grown>(&bytes.as_slice()).await?;
                    }
                    FilmUnreleased::LOGICAL_LABEL => {
                        next.send::<FilmUnreleased>(&actual_deposition_status)
                            .await?;
                    }
                    FilmClosed::LOGICAL_LABEL => {
                        next.send::<FilmClosed>(&actual_deposition_status).await?;
                    }
                    label => {
                        return Err(ShellError::message(format!(
                            "unexpected direct CVD32 operation {label}"
                        )));
                    }
                }
            }
        };
        let met_service = // Isolated MET7 direct service; not source/image validated or adopted.
// Keep pinned outside nonPOWER. Drop only the idle listener at the proved
// complete actual guest-return cut;7 and81 remain owned by the parent.
async {
    let actual_pattern_measurement = core::cell::Cell::new(Vec::new());
    let actual_pattern_report = core::cell::Cell::new(Vec::new());
    let actual_film_report = core::cell::Cell::new(Vec::new());
    let actual_profile_measurement = core::cell::Cell::new(Vec::new());
    let actual_profile_report = core::cell::Cell::new(Vec::new());
    let actual_validation = core::cell::Cell::new(Vec::new());
    let actual_reference_mount = core::cell::Cell::new(None);
    let actual_overlay_measurement = core::cell::Cell::new(None);
    let actual_film_inspection = core::cell::Cell::new(None);
    let actual_etch_inspection = core::cell::Cell::new(None);
    let actual_disposition = core::cell::Cell::new(None);

    async {
        // Textual frontier candidate only; exact projection must prove nine.
        let [mut input, mut validation_metrology, mut report_metrology,
            mut integration_notices, mut photo_notices, mut etch_notices,
            mut pattern_metrology, mut film_read, mut film_publication] = metrology.par()?;
// Draft only. Requires a separately proved general typed incoming-interest
// narrowing API (provisional name below), plus the exact source-par projection.
// A measurement head stays unreceived while its physical station is held.
// No deferred-submit queue is used: actual receive and submit remain together.
async {
    // The actual outstanding bus Reply needs its original request type so
    // that completion is sent on that request's existing typed wire output.
    enum StationReply<'bus> {
        Cd(choreofix::shell::imp::bus::Reply<'bus>),
        Film(choreofix::shell::imp::bus::Reply<'bus>),
        Profile(choreofix::shell::imp::bus::Reply<'bus>),
        Overlay(choreofix::shell::imp::bus::Reply<'bus>),
        FinalCd(choreofix::shell::imp::bus::Reply<'bus>),
        Verify(choreofix::shell::imp::bus::Reply<'bus>),
    }
    let mut station_reply: Option<StationReply<'_>> = None;
    let mut mount_reply: Option<choreofix::shell::imp::bus::Reply<'_>> = None;
    let mut datum_reply: Option<choreofix::shell::imp::bus::Reply<'_>> = None;
    let mut mount_request: Option<ResourceReceipt<'static, InstrumentRequest<STEPPER>>> = None;
    let mut cd_request: Option<ResourceReceipt<'static, InstrumentRequest<FINAL_CD>>> = None;
    let mut verify_request: Option<ResourceReceipt<'static, InstrumentRequest<THICKNESS_VERIFICATION>>> = None;
    let mut datum_request: Option<ResourceReceipt<'static, InstrumentRequest<REFERENCE_DATUM>>> = None;
    let mut working_stage: Option<hibana::Endpoint<'_, STAGE>> = None;
    let mut mounted_stage: Option<(hibana::Endpoint<'_, STAGE>, serde_json::Value)> = None;
    let mut verified_stage: Option<(hibana::Endpoint<'_, STAGE>, serde_json::Value)> = None;
    let mut calibrated = Vec::new();
    let mut profile = Vec::new();
    // This is the actual111 payload retained for its existing253 send while
    // the same actual M Reply finishes. It never determines service exit.
    let mut film_close_payload: Option<i32> = None;
    let missing_overlay = ReviewReply::from_bytes(br#"{"success":false,"message":"a current successful overlay measurement is required"}"#)?;
    loop {
        if !matches!(station_reply, Some(StationReply::Film(_)))
            && let Some(status) = film_close_payload.take()
        {
            film_result_producer.send::<FilmResultClosed>(&status).await?;
        }
        // These are actual held I/O/resource values, not saved protocol
        // progress. Only the six station request types are deferred. The
        // source still decides whether every remaining incoming is enabled.
        // In particular Datum166, real81/Stage8 and all actual EOFs stay live.
        let station_held = station_reply.is_some() || verified_stage.is_some()
            || cd_request.is_some() || verify_request.is_some();
        let next_input = async {
            if station_held {
                input.offer_incoming_except::<(
                    Dimension<CD>, Dimension<THICKNESS>, Dimension<PROFILE>,
                    Measure, Dimension<FINAL_CD>, Dimension<THICKNESS_VERIFICATION>,
                )>().await
            } else {
                input.offer_incoming().await
            }
        };
        let (completed, incoming) = hibana_runtime::race(
            async {
                let value = hibana_runtime::race(
                    async {
                        let value = match station_reply.as_mut() {
                            Some(StationReply::Cd(reply) | StationReply::Film(reply)
                                | StationReply::Profile(reply) | StationReply::Overlay(reply)
                                | StationReply::FinalCd(reply) | StationReply::Verify(reply)) => reply.await,
                            None => core::future::pending().await,
                        };
                        (Some(value), None, None)
                    },
                    hibana_runtime::race(
                        async {
                            let value = match mount_reply.as_mut() {
                                Some(reply) => reply.await,
                                None => core::future::pending().await,
                            };
                            (None, Some(value), None)
                        },
                        async {
                            let value = match datum_reply.as_mut() {
                                Some(reply) => reply.await,
                                None => core::future::pending().await,
                            };
                            (None, None, Some(value))
                        },
                    ),
                ).await;
                Ok::<_, ShellError>((Some(value), None))
            },
            async { Ok::<_, ShellError>((None, Some(next_input.await?))) },
        ).await?;
        if let Some((station_value, mount_value, datum_value)) = completed {
            // The completion branch contains no accepted RouteBranch.
            drop(incoming);
            if let Some(result) = station_value {
                let bytes = encode(&result)?;
                match station_reply.take().ok_or_else(|| ShellError::message("station Reply lost its actual request type"))? {
                    StationReply::Cd(_) => {
                        actual_pattern_measurement.set(bytes.clone());
                        input.send::<Reading<CD>>(&bytes.as_slice()).await?;
                    }
                    StationReply::Film(_) => {
                        // DATA83 remains the sole writer of completed M data.
                        film_result_producer.send::<MeasurementCompletion>(&bytes.as_slice()).await?;
                    }
                    StationReply::Profile(_) => {
                        profile = bytes;
                        actual_profile_measurement.set(profile.clone());
                        input.send::<Reading<PROFILE>>(&profile.as_slice()).await?;
                    }
                    StationReply::Overlay(_) => {
                        let (stage, _) = mounted_stage.as_mut().ok_or_else(|| ShellError::message("physical overlay lost its actual mounted Stage8"))?;
                        if result["success"] == true {
                            stage.send::<OverlayPassed>(&ReviewReply::from_bytes(&bytes)?).await?;
                            let (stage, _) = mounted_stage.take().expect("actual mounted Stage8");
                            input.send::<Loan<STAGE>>(stage).await?;
                            input.send::<Measured>(&bytes.as_slice()).await?;
                            actual_overlay_measurement.set(Some(bytes));
                        } else {
                            stage.send::<OverlayFailed>(&ReviewReply::from_bytes(&bytes)?).await?;
                            input.send::<Measured>(&bytes.as_slice()).await?;
                        }
                    }
                    StationReply::FinalCd(_) => {
                        let stage = working_stage.take().ok_or_else(|| ShellError::message("physical final CD lost its actual Stage8"))?;
                        input.send::<Loan<STAGE>>(stage).await?;
                        input.send::<Reading<FINAL_CD>>(&bytes.as_slice()).await?;
                    }
                    StationReply::Verify(_) => {
                        let mut stage = working_stage.take().ok_or_else(|| ShellError::message("physical verification lost its actual Stage8"))?;
                        if result["success"] == true {
                            stage.send::<ThicknessReady>(&ReviewReply::from_bytes(&bytes)?).await?;
                            verified_stage = Some((stage, result));
                        } else {
                            stage.send::<ThicknessDenied>(&ReviewReply::from_bytes(&bytes)?).await?;
                            input.send::<Loan<STAGE>>(stage).await?;
                        }
                        input.send::<Reading<THICKNESS_VERIFICATION>>(&bytes.as_slice()).await?;
                    }
                }
            }
            if let Some(result) = mount_value {
                drop(mount_reply.take());
                let bytes = encode(&result)?;
                let mut stage = working_stage.take().ok_or_else(|| ShellError::message("physical Mount lost its actual Stage8"))?;
                if result["success"] == true {
                    stage.send::<ReferenceMounted>(&ReviewReply::from_bytes(&bytes)?).await?;
                    actual_reference_mount.set(Some(result.clone()));
                    mounted_stage = Some((stage, result));
                } else {
                    stage.send::<ReferenceDenied>(&ReviewReply::from_bytes(&bytes)?).await?;
                    input.send::<Loan<STAGE>>(stage).await?;
                }
                input.send::<Mounted>(&bytes.as_slice()).await?;
            }
            if let Some(result) = datum_value {
                drop(datum_reply.take());
                let bytes = encode(&result)?;
                let (stage, verified) = verified_stage.as_mut().ok_or_else(|| ShellError::message("physical Datum lost its actual verification and Stage8"))?;
                if result["success"] == true {
                    let receipt = verified["data"]["receipt"].as_u64();
                    if receipt.is_none() || result["data"]["inputs"].as_array().is_none_or(|inputs| {
                        !matches!(inputs.as_slice(), [value] if value.as_u64() == receipt)
                    }) {
                        return Err(ShellError::message("the datum names a different thickness verification"));
                    }
                    stage.send::<DatumPassed>(&ReviewReply::from_bytes(&bytes)?).await?;
                    let (stage, _) = verified_stage.take().expect("actual verification Stage8");
                    input.send::<Loan<STAGE>>(stage).await?;
                } else {
                    stage.send::<DatumFailed>(&ReviewReply::from_bytes(&bytes)?).await?;
                }
                input.send::<Reading<REFERENCE_DATUM>>(&bytes.as_slice()).await?;
            }
            continue;
        }
        let next = incoming.ok_or_else(|| ShellError::message("missing actual MET7 branch"))?;
        match next.label() {
            Dimension::<CD>::LOGICAL_LABEL => {
                station_reply = Some(StationReply::Cd(effects.submit(next.recv::<Dimension<CD>>().await?)?));
            }
            Dimension::<THICKNESS>::LOGICAL_LABEL => {
                station_reply = Some(StationReply::Film(effects.submit(next.recv::<Dimension<THICKNESS>>().await?)?));
            }
            Dimension::<PROFILE>::LOGICAL_LABEL => {
                station_reply = Some(StationReply::Profile(effects.submit(next.recv::<Dimension<PROFILE>>().await?)?));
            }
            RequestReport::LOGICAL_LABEL => {
                next.recv::<RequestReport>().await?;
                let bytes = copy_actual(&actual_pattern_measurement);
                input.send::<PatternReport>(&bytes.as_slice()).await?;
                actual_pattern_report.set(bytes);
            }
            EtchCalibrated::LOGICAL_LABEL => {
                calibrated = next.recv::<EtchCalibrated>().await?.to_vec();
            }
            ReleaseEtch::LOGICAL_LABEL => {
                next.recv::<ReleaseEtch>().await?;
                input.send::<EtchNotice>(&calibrated.as_slice()).await?;
            }
            RequestProfileReport::LOGICAL_LABEL => {
                next.recv::<RequestProfileReport>().await?;
                actual_profile_report.set(profile.clone());
            }
                        Confirmation::<ALL_VALIDATED>::LOGICAL_LABEL => {
                let supplied_bytes = next.recv::<Confirmation<ALL_VALIDATED>>().await?.to_vec();
                let supplied = decode(&supplied_bytes)?;
                let validated = copy_actual(&actual_validation);
                let matches = decode(&validated).ok().as_ref() == Some(&supplied)
                    && current_validation_data(&validated, &validated,
                        [(&actual_pattern_measurement, &actual_pattern_report),
                         (actual_film_measurement, &actual_film_report),
                         (&actual_profile_measurement, &actual_profile_report)],
                        actual_exposure_data,
                        &(actual_alignment_data, actual_rate_data, actual_material_data, actual_growth_data, actual_withdrawal_data));
                if matches {
                    input.send::<ValidationPublished>(&ReviewReply::from_bytes(&validated)?).await?;
                    actual_published_validation.set(validated.clone());
                    input.send::<PublicationResult>(&validated.as_slice()).await?;
                } else {
                    let failure = encode(&json!({"success": false,
                        "message": "the current successful cross-reference result is required"}))?;
                    input.send::<ValidationRefused>(&ReviewReply::from_bytes(&failure)?).await?;
                    input.send::<PublicationResult>(&failure.as_slice()).await?;
                }
            }

            Mount::LOGICAL_LABEL => {
                let request = ResourceReceipt::retain(next.recv::<Mount>().await?);
                                        let validated = copy_actual(&actual_validation);
                        let publication = copy_actual(&actual_published_validation);
                        let published = current_validation_data(&validated, &publication,
                            [(&actual_pattern_measurement, &actual_pattern_report),
                             (actual_film_measurement, &actual_film_report),
                             (&actual_profile_measurement, &actual_profile_report)],
                            actual_exposure_data,
                            &(actual_alignment_data, actual_rate_data, actual_material_data, actual_growth_data, actual_withdrawal_data));

                if !published {
                    let bytes = encode(&json!({"success":false,"message":"current published validation is required to load the reference wafer"}))?;
                    input.send::<ReferenceValidationRefused>(&ReviewReply::from_bytes(&bytes)?).await?;
                    input.send::<Mounted>(&bytes.as_slice()).await?;
                } else {
                    if mount_request.is_some() {
                        return Err(ShellError::message("two actual Mount requests reached one unfinished source visit"));
                    }
                    let args = InstrumentRequest::<STEPPER>::try_from(request.as_bytes())?;
                    input.send::<Mount>(&args).await?;
                    mount_request = Some(request);
                }
            }
            ReferenceStage::LOGICAL_LABEL => {
                let mut stage = next.recv::<ReferenceStage>().await?;
                let request = mount_request.as_ref().ok_or_else(|| ShellError::message("actual ReferenceStage has no received Mount"))?;
                let args = InstrumentRequest::<STEPPER>::try_from(request.as_bytes())?;
                stage.send::<SensorPermit<STEPPER>>(&args).await?;
                if working_stage.replace(stage).is_some() {
                    return Err(ShellError::message("duplicate owned working Stage8"));
                }
            }
            Measure::LOGICAL_LABEL => {
                if mounted_stage.is_none() {
                    return Err(ShellError::message("overlay admitted without its actual mounted Stage8"));
                }
                station_reply = Some(StationReply::Overlay(effects.submit(next.recv::<Measure>().await?)?));
            }
            FINAL_CD => {
                let request = ResourceReceipt::retain(next.recv::<Dimension<FINAL_CD>>().await?);
                                        let validated = copy_actual(&actual_validation);
                        let publication = copy_actual(&actual_published_validation);
                        let published = current_validation_data(&validated, &publication,
                            [(&actual_pattern_measurement, &actual_pattern_report),
                             (actual_film_measurement, &actual_film_report),
                             (&actual_profile_measurement, &actual_profile_report)],
                            actual_exposure_data,
                            &(actual_alignment_data, actual_rate_data, actual_material_data, actual_growth_data, actual_withdrawal_data));

                if !published {
                    let bytes = encode(&json!({"success":false,"message":"current published validation is required to measure final CD"}))?;
                    input.send::<CdValidationRefused>(&ReviewReply::from_bytes(&bytes)?).await?;
                    input.send::<Reading<FINAL_CD>>(&bytes.as_slice()).await?;
                } else {
                    if cd_request.is_some() {
                        return Err(ShellError::message("two actual final CD requests reached one unfinished source visit"));
                    }
                    let args = InstrumentRequest::<FINAL_CD>::try_from(request.as_bytes())?;
                    input.send::<Dimension<FINAL_CD>>(&args).await?;
                    cd_request = Some(request);
                }
            }
            CdStage::LOGICAL_LABEL => {
                let mut stage = next.recv::<CdStage>().await?;
                let request = cd_request.as_ref().ok_or_else(|| ShellError::message("actual CdStage has no received final CD request"))?;
                let args = InstrumentRequest::<FINAL_CD>::try_from(request.as_bytes())?;
                stage.send::<SensorPermit<FINAL_CD>>(&args).await?;
                if working_stage.replace(stage).is_some() {
                    return Err(ShellError::message("duplicate owned working Stage8"));
                }
            }
            THICKNESS_VERIFICATION => {
                let request = ResourceReceipt::retain(next.recv::<Dimension<THICKNESS_VERIFICATION>>().await?);
                                        let validated = copy_actual(&actual_validation);
                        let publication = copy_actual(&actual_published_validation);
                        let published = current_validation_data(&validated, &publication,
                            [(&actual_pattern_measurement, &actual_pattern_report),
                             (actual_film_measurement, &actual_film_report),
                             (&actual_profile_measurement, &actual_profile_report)],
                            actual_exposure_data,
                            &(actual_alignment_data, actual_rate_data, actual_material_data, actual_growth_data, actual_withdrawal_data));

                if !published {
                    let bytes = encode(&json!({"success":false,"message":"current published validation is required to verify thickness"}))?;
                    input.send::<ThicknessValidationRefused>(&ReviewReply::from_bytes(&bytes)?).await?;
                    input.send::<Reading<THICKNESS_VERIFICATION>>(&bytes.as_slice()).await?;
                } else {
                    if verify_request.is_some() {
                        return Err(ShellError::message("two actual verification requests reached one unfinished source visit"));
                    }
                    let args = InstrumentRequest::<THICKNESS_VERIFICATION>::try_from(request.as_bytes())?;
                    input.send::<Dimension<THICKNESS_VERIFICATION>>(&args).await?;
                    verify_request = Some(request);
                }
            }
            ThicknessStage::LOGICAL_LABEL => {
                let mut stage = next.recv::<ThicknessStage>().await?;
                let request = verify_request.as_ref().ok_or_else(|| ShellError::message("actual ThicknessStage has no received verification"))?;
                let args = InstrumentRequest::<THICKNESS_VERIFICATION>::try_from(request.as_bytes())?;
                stage.send::<SensorPermit<THICKNESS_VERIFICATION>>(&args).await?;
                if working_stage.replace(stage).is_some() {
                    return Err(ShellError::message("duplicate owned working Stage8"));
                }
            }
            REFERENCE_DATUM => {
                let request = ResourceReceipt::retain(next.recv::<Dimension<REFERENCE_DATUM>>().await?);
                if datum_request.is_some() || datum_reply.is_some() {
                    return Err(ShellError::message("two actual Datum requests reached one unfinished source visit"));
                }
                let (stage, _) = verified_stage.as_mut().ok_or_else(|| ShellError::message("datum admitted without its actual verification Stage8"))?;
                let args = InstrumentRequest::<REFERENCE_DATUM>::try_from(request.as_bytes())?;
                stage.send::<SensorPermit<REFERENCE_DATUM>>(&args).await?;
                datum_request = Some(request);
            }
            SensorPermit::<STEPPER>::LOGICAL_LABEL => {
                // The single real8 selects one Stage transaction. Each arm
                // consumes the original request and this actual typed permit.
                match (mount_request.take(), cd_request.take(), verify_request.take(), datum_request.take()) {
                    (Some(request), None, None, None) => {
                        let permit = ResourceReceipt::retain(next.recv::<SensorPermit<STEPPER>>().await?);
                        mount_reply = Some(effects.submit_resources([request, permit])?);
                    }
                    (None, Some(request), None, None) => {
                        let permit = ResourceReceipt::retain(next.recv::<SensorPermit<FINAL_CD>>().await?);
                        station_reply = Some(StationReply::FinalCd(effects.submit_resources([request, permit])?));
                    }
                    (None, None, Some(request), None) => {
                        let permit = ResourceReceipt::retain(next.recv::<SensorPermit<THICKNESS_VERIFICATION>>().await?);
                        station_reply = Some(StationReply::Verify(effects.submit_resources([request, permit])?));
                    }
                    (None, None, None, Some(request)) => {
                        let permit = ResourceReceipt::retain(next.recv::<SensorPermit<REFERENCE_DATUM>>().await?);
                        datum_reply = Some(effects.submit_resources([request, permit])?);
                    }
                    _ => return Err(ShellError::message("actual SensorPermit81 has no unique received Stage transaction")),
                }
            }
                        FilmIntegrity::LOGICAL_LABEL => {
                let args = InstrumentRequest::<FILM_INTEGRITY>::try_from(
                    next.recv::<FilmIntegrity>().await?.as_bytes())?;
                let mount = copy_actual(&actual_reference_mount);
                let measured = copy_actual(&actual_overlay_measurement);
                if let Some(overlay) = current_overlay_receipt(mount.as_ref(), measured.as_ref()) {
                    input.send::<FilmOverlayReceipt>(&ReviewReply::from_bytes(&overlay)?).await?;
                    input.send::<FilmIntegrity>(&args).await?;
                } else {
                    input.send::<FilmOverlayMissing>(&missing_overlay).await?;
                }
            }
            Uniformity::LOGICAL_LABEL => {
                let args = InstrumentRequest::<ETCH_CHAMBER>::try_from(
                    next.recv::<Uniformity>().await?.as_bytes())?;
                let mount = copy_actual(&actual_reference_mount);
                let measured = copy_actual(&actual_overlay_measurement);
                if let Some(overlay) = current_overlay_receipt(mount.as_ref(), measured.as_ref()) {
                    input.send::<OverlayReceipt>(&ReviewReply::from_bytes(&overlay)?).await?;
                    input.send::<Uniformity>(&args).await?;
                } else {
                    input.send::<OverlayMissing>(&missing_overlay).await?;
                }
            }
            FilmInspection::LOGICAL_LABEL => {
                let bytes = next.recv::<FilmInspection>().await?.to_vec();
                let result = decode(&bytes)?;
                if result["success"] == true {
                    actual_film_inspection.set(Some(result));
                }
                input.send::<FilmResult>(&bytes.as_slice()).await?;
            }
            EtchInspection::LOGICAL_LABEL => {
                let bytes = next.recv::<EtchInspection>().await?.to_vec();
                let result = decode(&bytes)?;
                if result["success"] == true {
                    actual_etch_inspection.set(Some(result));
                }
                input.send::<UniformityResult>(&bytes.as_slice()).await?;
            }

                        CONFIRM_DEP => {
                next.recv::<ReadFabricationValidation<CONFIRM_DEP>>().await?;

                let validated = copy_actual(&actual_validation);
                let publication = copy_actual(&actual_published_validation);
                let published = current_validation_data(&validated, &publication,
                    [(&actual_pattern_measurement, &actual_pattern_report),
                     (actual_film_measurement, &actual_film_report),
                     (&actual_profile_measurement, &actual_profile_report)],
                    actual_exposure_data,
                    &(actual_alignment_data, actual_rate_data, actual_material_data, actual_growth_data, actual_withdrawal_data));
                let response = if published { validated } else {
                    encode(&json!({"success": false, "message": "no current published validation"}))?
                };

                input.send::<FabricationValidation<CONFIRM_DEP>>(&response.as_slice()).await?;
            }
            DEP_DISPOSITION => {
                let bytes = next.recv::<ReadDisposition<DEP_DISPOSITION>>().await?;
                let actual = copy_actual(&actual_disposition);
                let response = if decode(bytes).is_ok_and(|value| value == json!({})) {
                    match actual.as_ref() {
                        Some(value) => encode(value)?,
                        None => encode(&json!({"success": false, "message": "no published lot disposition"}))?,
                    }
                } else {
                    encode(&json!({"success": false, "message": "write {} to request the lot disposition"}))?
                };
                input.send::<LotDisposition<DEP_DISPOSITION>>(&response.as_slice()).await?;
            }

            AlignmentPassed::LOGICAL_LABEL => {
                let actual = next.recv::<AlignmentPassed>().await?.to_vec();
                input.send::<FilmNotice>(&actual.as_slice()).await?;
            }
            FilmUnreleased::LOGICAL_LABEL => {
                next.recv::<FilmUnreleased>().await?;
                input.send::<FilmNotice>(&&[][..]).await?;
            }
            FilmDone::LOGICAL_LABEL => {
                let status = next.recv::<FilmDone>().await?;
                if film_close_payload.replace(status).is_some() {
                    return Err(ShellError::message("duplicate actual FilmDone payload before its253 forwarding"));
                }
            }
            ValidationExit::LOGICAL_LABEL => {
                let status = next.recv::<ValidationExit>().await?;
                input.send::<ValidationPublicationsClosed>(&status).await?;
            }
            OverlayClosed::LOGICAL_LABEL => {
                let status = next.recv::<OverlayClosed>().await?;
                input.send::<ReferenceClosed>(&status).await?;
            }
            CdClosed::LOGICAL_LABEL => {
                let status = next.recv::<CdClosed>().await?;
                input.send::<CdClosed>(&status).await?;
            }
            ThicknessClosed::LOGICAL_LABEL => {
                let status = next.recv::<ThicknessClosed>().await?;
                input.send::<ThicknessClosed>(&status).await?;
            }
            EtchReleaseClosed::LOGICAL_LABEL => {
                let status = next.recv::<EtchReleaseClosed>().await?;
                input.send::<EtchNoticeClosed>(&status).await?;
            }
            EtchMeasurementsClosed::LOGICAL_LABEL => {
                let _actual_status = next.recv::<EtchMeasurementsClosed>().await?;
            }
            ReferenceChecksClosed::LOGICAL_LABEL => {
                let _actual_status = next.recv::<ReferenceChecksClosed>().await?;
            }
            DEP_VALIDATION_EXIT => {
                let _actual_status = next.recv::<ValidationReadClosed<DEP_VALIDATION_EXIT>>().await?;
            }
            label => return Err::<(), ShellError>(ShellError::message(format!("unexpected direct shared MET7 operation {label}"))),
        }
    }
}
;
// The real108 publication operand follows an actual252 result in source18.
// It stays independent of a later G/Rate/A and its outstanding physical Reply.
// DATA83's exact252 receive is the sole writer of completed measurement data.
async {
    let status = loop {
        let next = film_publication.offer_incoming().await?;
        match next.label() {
            RequestFilmReport::LOGICAL_LABEL => {
                next.recv::<RequestFilmReport>().await?;
                let actual = copy_actual(actual_film_measurement);
                if actual.is_empty() {
                    return Err(ShellError::message("actual Film publication has no completed measurement bytes"));
                }
                actual_film_report.set(actual);
            }
            FilmResultClosed::LOGICAL_LABEL => {
                break next.recv::<FilmResultClosed>().await?;
            }
            label => return Err(ShellError::message(format!("unexpected Film publication input {label}"))),
        }
    };
    Ok::<i32, ShellError>(status)
}
;
// The actual CrossReference receiver snapshots actual report data after the
// accepted request, forwards its exact arguments and retains its real reply.
async {
    let status = loop {
        let next = validation_metrology.offer_incoming().await?;
        match next.label() {
            CrossReferenceExit::LOGICAL_LABEL => {
                let status = next.recv::<CrossReferenceExit>().await?;
                validation_metrology.send::<ValidationClosed>(&status).await?;
                break status;
            }
            CrossReference::LOGICAL_LABEL => {
                let request = next.recv::<CrossReference>().await?.as_bytes().try_into()?;
                let pattern = copy_actual(&actual_pattern_measurement);
                let published_pattern = copy_actual(&actual_pattern_report);
                let film = copy_actual(actual_film_measurement);
                let published_film = copy_actual(&actual_film_report);
                let profile = copy_actual(&actual_profile_measurement);
                let published_profile = copy_actual(&actual_profile_report);
                let receipts = [(&pattern, &published_pattern), (&film, &published_film),
                    (&profile, &published_profile)].map(|(measured, published)| {
                    let value = decode(published).ok()?;
                    if measured != published || value["success"] != true { return None; }
                    value["data"]["receipt"].as_u64()
                });
                let bytes = if let [Some(cd), Some(film), Some(profile)] = receipts {
                    validation_metrology.send::<CrossReference>(&request).await?;
                    let bytes = validation_metrology.recv::<CrossReferenceResult>().await?.to_vec();
                    let result = decode(&bytes)?;
                    if result["success"] == true && result["data"]["inputs"].as_array().is_none_or(|inputs| {
                        inputs.len() != 3 || ![cd, film, profile].into_iter().all(|receipt|
                            inputs.iter().any(|input| input.as_u64() == Some(receipt)))
                    }) {
                        return Err(ShellError::message("cross-reference result names different measurements"));
                    }
                    bytes
                } else {
                    let bytes = encode(&json!({"success": false,
                        "message": "three published measurement results are required"}))?;
                    validation_metrology.send::<CrossReferenceFailed>(&ReviewReply::from_bytes(&bytes)?).await?;
                    validation_metrology.recv::<CrossReferenceResult>().await?.to_vec()
                };
                actual_validation.set(bytes.clone());
                validation_metrology.send::<CrossReferenceResult>(&bytes.as_slice()).await?;
            }
            label => return Err(ShellError::message(format!("unexpected validation MET7 input {label}"))),
        }
    };
    Ok::<i32, ShellError>(status)
}
;
// The genuine zero-work Pattern close remains an independent MET7 operand.
// Actual CD/report requests now belong to the common-input choice above.
async {
    let status = pattern_metrology.recv::<PatternMeasurementsClosed>().await?;
    Ok::<i32, ShellError>(status)
}
;
// Control's report-read stream is independent of physical M/PROFILE and of
// their result delivery. It reads only the last actually requested report.
async {
    let status = loop {
        let next = report_metrology.offer_incoming().await?;
        match next.label() {
            ReadFilmReport::LOGICAL_LABEL => {
                next.recv::<ReadFilmReport>().await?;
                let bytes = copy_actual(&actual_film_report);
                report_metrology.send::<FilmReport>(&bytes.as_slice()).await?;
            }
            ReadEtchReport::LOGICAL_LABEL => {
                next.recv::<ReadEtchReport>().await?;
                let bytes = copy_actual(&actual_profile_report);
                report_metrology.send::<EtchProfileReport>(&bytes.as_slice()).await?;
            }
            Exit::LOGICAL_LABEL => break next.recv::<Exit>().await?,
            label => return Err(ShellError::message(format!("unexpected report MET7 input {label}"))),
        }
    };
    Ok::<i32, ShellError>(status)
}
;
// Integration's actual validation/disposition operand. A disposition is
// immutable published business data, matched to the two actual inspections.
async {
    let status = loop {
        let next = integration_notices.offer_incoming().await?;
        match next.label() {
            ReadValidation::LOGICAL_LABEL => {
                next.recv::<ReadValidation>().await?;

                let validated = copy_actual(&actual_validation);
                let publication = copy_actual(&actual_published_validation);
                let published = current_validation_data(&validated, &publication,
                    [(&actual_pattern_measurement, &actual_pattern_report),
                     (actual_film_measurement, &actual_film_report),
                     (&actual_profile_measurement, &actual_profile_report)],
                    actual_exposure_data,
                    &(actual_alignment_data, actual_rate_data, actual_material_data, actual_growth_data, actual_withdrawal_data));
                let response = if published { validated } else {
                    encode(&json!({"success": false, "message": "no current published validation"}))?
                };

                integration_notices.send::<Validated>(&response.as_slice()).await?;
            }
            PublishDisposition::LOGICAL_LABEL => {
                let requested = decode(next.recv::<PublishDisposition>().await?).ok();
                let mount = copy_actual(&actual_reference_mount);
                let measured = copy_actual(&actual_overlay_measurement);
                let overlay = current_overlay_receipt(mount.as_ref(), measured.as_ref())
                    .and_then(|bytes| decode(&bytes).ok())
                    .and_then(|result| result["data"]["receipt"].as_u64());
                let film_inspection = copy_actual(&actual_film_inspection);
                let etch_inspection = copy_actual(&actual_etch_inspection);
                let receipt = |result: Option<&serde_json::Value>| {
                    let result = result?;
                    let overlay = overlay?;
                    result["data"]["inputs"].as_array()?.contains(&json!(overlay))
                        .then(|| result["data"]["receipt"].as_u64()).flatten()
                };
                let current = copy_actual(&actual_disposition);
                let accepted = if let Some(requested) = requested {
                    if let Some(current) = current.as_ref() {
                        *current == requested
                    } else if let (Some(film), Some(etch)) =
                        (receipt(film_inspection.as_ref()), receipt(etch_inspection.as_ref()))
                        && requested["lot_disposition"].as_str()
                            .is_some_and(|decision| !decision.trim().is_empty())
                        && requested["inspection"] == json!({
                            "film_integrity_check": film, "etch_uniformity_check": etch,
                        })
                    {
                        actual_disposition.set(Some(requested));
                        true
                    } else { false }
                } else { false };
                let response = if accepted {
                    encode(copy_actual(&actual_disposition).as_ref()
                        .expect("accepted actual disposition"))?
                } else {
                    encode(&json!({"success": false,
                        "message": "a lot disposition requires both current inspection receipts and cannot replace a published decision"}))?
                };
                integration_notices.send::<DispositionPublished>(&response.as_slice()).await?;
            }
            IntegrationExit::LOGICAL_LABEL => break next.recv::<IntegrationExit>().await?,
            label => return Err(ShellError::message(format!("unexpected integration notice {label}"))),
        }
    };
    Ok::<i32, ShellError>(status)
}
;
// Actual photo notice operand. Reads observe actual completed data after
// their own receive; source EOF ends this same projected borrow.
async {
    let status = loop {
        let next = photo_notices.offer_incoming().await?;
        match next.label() {
            CONFIRM_LITHO => {
                next.recv::<ReadFabricationValidation<CONFIRM_LITHO>>().await?;

                let validated = copy_actual(&actual_validation);
                let publication = copy_actual(&actual_published_validation);
                let published = current_validation_data(&validated, &publication,
                    [(&actual_pattern_measurement, &actual_pattern_report),
                     (actual_film_measurement, &actual_film_report),
                     (&actual_profile_measurement, &actual_profile_report)],
                    actual_exposure_data,
                    &(actual_alignment_data, actual_rate_data, actual_material_data, actual_growth_data, actual_withdrawal_data));
                let response = if published { validated } else {
                    encode(&json!({"success": false, "message": "no current published validation"}))?
                };

                photo_notices.send::<FabricationValidation<CONFIRM_LITHO>>(&response.as_slice()).await?;
            }
            LITHO_DISPOSITION => {
                let bytes = next.recv::<ReadDisposition<LITHO_DISPOSITION>>().await?;
                let actual = copy_actual(&actual_disposition);
                let response = if decode(bytes).is_ok_and(|value| value == json!({})) {
                    match actual.as_ref() {
                        Some(value) => encode(value)?,
                        None => encode(&json!({"success": false, "message": "no published lot disposition"}))?,
                    }
                } else {
                    encode(&json!({"success": false, "message": "write {} to request the lot disposition"}))?
                };
                photo_notices.send::<LotDisposition<LITHO_DISPOSITION>>(&response.as_slice()).await?;
            }
            LITHO_VALIDATION_EXIT => break next.recv::<ValidationReadClosed<LITHO_VALIDATION_EXIT>>().await?,
            label => return Err(ShellError::message(format!("unexpected photo notice {label}"))),
        }
    };
    Ok::<i32, ShellError>(status)
}
;
// Actual etch notice operand. Reads observe actual completed data after
// their own receive; source EOF ends this same projected borrow.
async {
    let status = loop {
        let next = etch_notices.offer_incoming().await?;
        match next.label() {
            CONFIRM_ETCH => {
                next.recv::<ReadFabricationValidation<CONFIRM_ETCH>>().await?;

                let validated = copy_actual(&actual_validation);
                let publication = copy_actual(&actual_published_validation);
                let published = current_validation_data(&validated, &publication,
                    [(&actual_pattern_measurement, &actual_pattern_report),
                     (actual_film_measurement, &actual_film_report),
                     (&actual_profile_measurement, &actual_profile_report)],
                    actual_exposure_data,
                    &(actual_alignment_data, actual_rate_data, actual_material_data, actual_growth_data, actual_withdrawal_data));
                let response = if published { validated } else {
                    encode(&json!({"success": false, "message": "no current published validation"}))?
                };

                etch_notices.send::<FabricationValidation<CONFIRM_ETCH>>(&response.as_slice()).await?;
            }
            ETCH_DISPOSITION => {
                let bytes = next.recv::<ReadDisposition<ETCH_DISPOSITION>>().await?;
                let actual = copy_actual(&actual_disposition);
                let response = if decode(bytes).is_ok_and(|value| value == json!({})) {
                    match actual.as_ref() {
                        Some(value) => encode(value)?,
                        None => encode(&json!({"success": false, "message": "no published lot disposition"}))?,
                    }
                } else {
                    encode(&json!({"success": false, "message": "write {} to request the lot disposition"}))?
                };
                etch_notices.send::<LotDisposition<ETCH_DISPOSITION>>(&response.as_slice()).await?;
            }
            ETCH_VALIDATION_EXIT => break next.recv::<ValidationReadClosed<ETCH_VALIDATION_EXIT>>().await?,
            label => return Err(ShellError::message(format!("unexpected etch notice {label}"))),
        }
    };
    Ok::<i32, ShellError>(status)
}
;
// Inline real public read forwarding for prepared source10. Not compiled or
// adopted. Bindings: actual independent MET7 public-reading fragment.
// Public73->7 Read199 and7->73 Reading remain unchanged. DATA83 is the real
// single owner of physical252 bytes and requested FIFO file contents.
async {
    loop {
        let next = film_read.offer().await?;
        if next.label() == FilmReaderClosed::LOGICAL_LABEL {
            let status = next.recv::<FilmReaderClosed>().await?;
            film_read.send::<FilmReaderClosed>(&status).await?;
            break;
        }
        let request = FdReadReq::request(&next.recv::<ReadFilmReading>().await?);
        film_read.send::<ReadFilmReading>(&request).await?;
        let bytes = film_read.recv::<Reading<THICKNESS>>().await?.to_vec();
        film_read.send::<Reading<THICKNESS>>(&bytes.as_slice()).await?;
    }
    Ok::<(), ShellError>(())
};
        Ok::<(), ShellError>(())
    }.await?;
    Ok::<(), ShellError>(())
}
;
        let main_work = async {
            let (late_values, (mut photo_metadata, cvd_metadata, etch_metadata,
    mut calibration_data, mut measure_metadata, mut etch_measure_metadata,
    control_metadata, integration_metadata, reference_metadata,
    final_cd_metadata, thickness_metadata, mut pattern_metadata,
    measurer, operator, pattern_monitor, photo_finish_data, plasma,
    calibration_file, measure_inbox, etch_measure_endpoint, dose_endpoint, power, pattern_check,
    returned_head_resources)) = async {
    async {
// Direct owned53 service. Its real8 Dose child never owns a second53 view.
// Actual243 can close the A producer while Dose or Profile remains partial.
async {
    let mut working_dose_stage: Option<hibana::Endpoint<'_, STAGE>> = None;
    let mut dose_arguments: Option<serde_json::Value> = None;
    let mut dose_ready: Option<(hibana::Endpoint<'_, STAGE>, serde_json::Value)> = None;
    let mut calibrated_dose: Option<serde_json::Value> = None;
    let mut actual_calibration: Option<serde_json::Value> = None;
    loop {
let stage_held = working_dose_stage.is_some();
let (mut actual_dose_branch, monitor_branch) = hibana_runtime::race(
    async {
        match working_dose_stage.as_mut() {
            Some(stage) => Ok::<_, ShellError>((Some(stage.offer().await?), None)),
            None => core::future::pending().await,
        }
    },
    async {
        let next = if stage_held {
            dose_monitor.offer_incoming().await?
        } else {
            dose_monitor.offer().await?
        };
        Ok::<_, ShellError>((None, Some(next)))
    },
).await?;
if actual_dose_branch.is_some() {
    let next = actual_dose_branch.take().ok_or_else(||
        ShellError::message("missing actual Dose Stage8 branch"))?;
    drop(actual_dose_branch);
    drop(monitor_branch);
    if next.is::<MonitorRequest<EXPOSURE_DOSE>>() {
        let received = next.recv::<MonitorRequest<EXPOSURE_DOSE>>().await?;
        let arguments: serde_json::Value = decode(received.as_bytes())?;
        let args = InstrumentRequest::<EXPOSURE_DOSE>::try_from(received.as_bytes())?;
        let stage = working_dose_stage.as_mut().ok_or_else(||
            ShellError::message("Dose request lost its actual Stage8"))?;
        stage.send::<MonitorRequest<EXPOSURE_DOSE>>(&args).await?;
        if dose_arguments.replace(arguments).is_some() {
            return Err(ShellError::message("overlapping actual Dose request arguments"));
        }
    } else if next.is::<DoseCompletion>() {
        let bytes = next.recv::<DoseCompletion>().await?.to_vec();
        let result: serde_json::Value = decode(&bytes)?;
        let arguments = dose_arguments.take().ok_or_else(||
            ShellError::message("Dose reply has no actual request arguments"))?;
        let stage = working_dose_stage.as_mut().ok_or_else(||
            ShellError::message("Dose reply lost its actual Stage8"))?;
        if result["success"] == true {
            stage.send::<DosePassed>(&ReviewReply::from_bytes(&bytes)?).await?;
            let stage = working_dose_stage.take().ok_or_else(||
                ShellError::message("Dose completion lost its actual Stage8"))?;
            if dose_ready.replace((stage, physical_completion(arguments, result))).is_some() {
                return Err(ShellError::message("duplicate actual8 Dose result"));
            }
        } else {
            stage.send::<DoseFailed>(&ReviewReply::from_bytes(&bytes)?).await?;
        }
    } else {
        return Err(ShellError::message("unexpected actual Dose Stage8 operation"));
    }
    continue;
}
drop(actual_dose_branch);
let next = monitor_branch.ok_or_else(||
    ShellError::message("missing actual Dose/Alignment branch"))?;
        match next.label() {
            AlignmentInputClosed::LOGICAL_LABEL => {
                let status = next.recv::<AlignmentInputClosed>().await?;
                dose_monitor.send::<AlignmentProducerClosed>(&status).await?;
            }
            Exit::LOGICAL_LABEL => {
                let status = next.recv::<Exit>().await?;
                if working_dose_stage.is_some() || dose_arguments.is_some() || dose_ready.is_some()
                    || calibrated_dose.is_some() || actual_calibration.is_some()
                { return Err(ShellError::message("actual53 Exit precedes its owned8 or calibration data")); }
                dose_monitor.send::<DoseResultClosed>(&status).await?;
                dose_monitor.send::<ProfileResultClosed>(&status).await?;
                break;
            }
            ReadAlignment::LOGICAL_LABEL => {
                let request = ResourceReceipt::retain(next.recv::<ReadAlignment>().await?);
                let owned_stepper = dose_monitor.recv::<Loan<STEPPER>>().await?;
                let mut stage = dose_monitor.recv::<Loan<STAGE>>().await?;
                let args = InstrumentRequest::<DEPOSITOR_ALIGNMENT>::try_from(request.as_bytes())?;
                stage.send::<SensorPermit<DEPOSITOR_ALIGNMENT>>(&args).await?;
                let permit = dose_monitor.recv::<SensorPermit<DEPOSITOR_ALIGNMENT>>().await?;
                let result = effects.apply_resources([request, permit.into()]).await?;
                let bytes = encode(&result)?;
                dose_monitor.send::<Loan<STAGE>>(stage).await?;
                dose_monitor.send::<Loan<STEPPER>>(owned_stepper).await?;
                dose_monitor.send::<AlignmentReading>(&bytes.as_slice()).await?;
                if result["success"] == true {
                    dose_monitor.send::<AlignmentPassed>(&ReviewReply::from_bytes(&bytes)?).await?;
                } else {
                    dose_monitor.send::<AlignmentFailed>(&ReviewReply::from_bytes(&bytes)?).await?;
                }
            }
            label if label == Loan::<STAGE>::LOGICAL_LABEL => {
                if let Some((stage, calibrated)) = dose_ready.take() {
                    next.send::<Loan<STAGE>>(stage).await?;
                    if calibrated_dose.replace(calibrated).is_some() {
                        return Err(ShellError::message("duplicate actual Dose calibration"));
                    }
                } else {
                    let stage = next.recv::<Loan<STAGE>>().await?;
                    if working_dose_stage.is_some() || dose_arguments.is_some() || calibrated_dose.is_some() || actual_calibration.is_some() {
                        return Err(ShellError::message("new actual8 precedes prior E calibration return"));
                    }
                    working_dose_stage = Some(stage);
                }
            }
            ProfileCompletion::LOGICAL_LABEL => {
                let profile = next.recv::<ProfileCompletion>().await?.to_vec();
                let calibrated = calibrated_dose.take().ok_or_else(||
                    ShellError::message("actual53 Profile completion lacks actual Dose payload"))?;
                let calibration = json!({"dose": calibrated, "profile": decode(&profile)?});
                let bytes = encode(&calibration)?;
                dose_monitor.send::<ProfileCompletion>(&bytes.as_slice()).await?;
                if actual_calibration.replace(calibration).is_some() {
                    return Err(ShellError::message("duplicate actual53 calibration before186"));
                }
            }
            ExposureCompletion::LOGICAL_LABEL => {
                let completed = next.recv::<ExposureCompletion>().await?.to_vec();
                let calibration = actual_calibration.take().ok_or_else(||
                    ShellError::message("actual53 Exposure completion lacks actual calibration"))?;
                validate_calibrated_exposure(&calibration, &decode(&completed)?)?;
                dose_monitor.send::<ExposureCompletion>(&completed.as_slice()).await?;
            }
            label => return Err(ShellError::message(format!("unexpected direct Dose/Alignment input {label}"))),
        }
    }
    Ok::<_, ShellError>(dose_monitor)
};

// Direct RIE44 lifetime137. The two actual189/152 EOF orders are literal.
// Options contain only the actual affine46/50 values; they never select work.
// Real final96 may complete while Etch/Reference peers still have work.
async {
    let mut chamber = Some(chamber);
    let mut etcher = Some(etcher);
    loop {
        let incoming = rie.offer().await?;
        match incoming.label() {
            label if label == MountedWafer::<PATTERN_WAFER>::LOGICAL_LABEL => {
                if let Some(actual) = chamber.take() {
                    // The only unpaired outgoing96 is the genuine final44->33 handback.
                    incoming.send::<MountedWafer<PATTERN_WAFER>>(actual).await?;
                } else {
                    // The actual46 returned from21 through45; no completed marker.
                    chamber = Some(incoming.recv::<MountedWafer<PATTERN_WAFER>>().await?);
                }
            }
            PatternEtch::LOGICAL_LABEL => {
                let request = ResourceReceipt::retain(incoming.recv::<PatternEtch>().await?);
                let args = InstrumentRequest::<PATTERN_ETCH>::try_from(request.as_bytes())?;
                rie.send::<PatternEtch>(&args).await?;
                rie.send::<PatternEtch>(&args).await?;
                let permit = ResourceReceipt::retain(
                    rie.recv::<ChamberPermit<PATTERN_ETCH>>().await?,
                );
                let physical = effects.submit_resources([request, permit])?;
                let result = physical.await;
                let bytes = encode(&result)?;
                if result["success"] == true {
                    rie.send::<PatternLoaded>(&ReviewReply::from_bytes(&bytes)?).await?;
                    // This is the actual85 commit. An older99 cannot overwrite
                    // the latest physical P outcome after this accepted send.
                    actual_pattern_outcome.set(Some(result));
                    let actual = chamber.take().ok_or_else(|| ShellError::message(
                        "Pattern success does not own its actual46"))?;
                    rie.send::<MountedWafer<PATTERN_WAFER>>(actual).await?;
                    // Continue44 while the actual46 is held by21/45. The ordinary
                    // offer above receives that same46 when its real handback arrives.
                } else {
                    let failed = ReviewReply::from_bytes(&bytes)?;
                    rie.send::<PatternFailed>(&failed).await?;
                    // This is the first actual86 commit, matching body70.
                    actual_pattern_outcome.set(Some(result));
                    rie.send::<PatternFailed>(&failed).await?;
                }
            }
            label if label == ChamberPermit::<ETCH_PROFILE>::LOGICAL_LABEL => {
                // The actual70 request reached owned45 before this real permit.
                // Receive it before the original6 offer may transfer actual8.
                let mut permit = ResourceReceipt::retain(
                    incoming.recv::<ChamberPermit<ETCH_PROFILE>>().await?,
                );
                let mut stage = rie.recv::<Loan<STAGE>>().await?;
                loop {
                    // The same guest request was forwarded45->8. These two
                    // actual receipts remain the existing effect-I/O boundary.
                    let request = ResourceReceipt::retain(stage.recv::<Profile>().await?);
                    let arguments = decode(request.as_bytes())?;
                    let result = effects.apply_resources([request, permit]).await?;
                    let bytes = encode(&result)?;
                    if result["success"] == true {
                        let passed = ReviewReply::from_bytes(&bytes)?;
                        rie.send::<ProfilePassed>(&passed).await?;
                        stage.recv::<ProfilePassed>().await?;
                        rie.send::<ProfilePassed>(&passed).await?;
                        let completed = encode(&json!({"arguments": arguments, "result": result}))?;
                        rie.send::<ProfileCompletion>(&completed.as_slice()).await?;
                        rie.send::<ProfileReading>(&bytes.as_slice()).await?;
                        let exposure = rie.recv::<ExposureCompletion>().await?;
                        exposure_completion_receipt(&decode(exposure)?)?;
                        // The actual6 sender retained its1532 offer before
                        // transferring8 here. This is the final real44->6 return.
                        rie.send::<Loan<STAGE>>(stage).await?;
                        break;
                    }
                    let failed = ReviewReply::from_bytes(&bytes)?;
                    rie.send::<ProfileFailed>(&failed).await?;
                    stage.recv::<ProfileFailed>().await?;
                    rie.send::<ProfileFailed>(&failed).await?;
                    rie.send::<ProfileReading>(&bytes.as_slice()).await?;
                    // Retain the actual8 for retry. A fresh received70 request
                    // must produce a new45 permit and a new forwarded8 receipt.
                    permit = ResourceReceipt::retain(
                        rie.recv::<ChamberPermit<ETCH_PROFILE>>().await?,
                    );
                }
            }
            ReactiveEtch::LOGICAL_LABEL => {
                let request = ResourceReceipt::retain(incoming.recv::<ReactiveEtch>().await?);
                let args = InstrumentRequest::<REACTIVE_ION_ETCH>::try_from(request.as_bytes())?;
                rie.send::<ReactiveEtch>(&args).await?;
                let permit = rie.recv::<ChamberPermit<REACTIVE_ION_ETCH>>().await?;
                let result = effects.apply_resources([request, permit.into()]).await?;
                let bytes = encode(&result)?;
                if result["success"] == true {
                    rie.send::<EtchLoaded>(&ReviewReply::from_bytes(&bytes)?).await?;
                    actual_etch_load.set(Some(result));
                    etcher.as_mut().ok_or_else(|| ShellError::message("Etch outcome does not own its actual50"))?.send::<EtchResult>(&bytes.as_slice()).await?;
                    let actual = etcher.take().ok_or_else(|| ShellError::message(
                        "Etch success does not own its actual50"))?;
                    rie.send::<EtchResidentTransfer>(actual).await?;
                    // Rate/Stress own that exact50. Other real44 operations remain
                    // directly available, including the independent photo EOF/96.
                } else {
                    rie.send::<EtchFailed>(&ReviewReply::from_bytes(&bytes)?).await?;
                    actual_etch_load.set(Some(result));
                    etcher.as_mut().ok_or_else(|| ShellError::message("Etch outcome does not own its actual50"))?.send::<EtchResult>(&bytes.as_slice()).await?;
                }
            }
            Uniformity::LOGICAL_LABEL => {
                let request = ResourceReceipt::retain(incoming.recv::<Uniformity>().await?);
                let args = InstrumentRequest::<ETCH_CHAMBER>::try_from(request.as_bytes())?;
                rie.send::<Uniformity>(&args).await?;
                let permission = rie.offer_incoming().await?;
                let bytes = match permission.label() {
                    label if label == ChamberPermit::<ETCH_CHAMBER>::LOGICAL_LABEL => {
                        let permit = permission.recv::<ChamberPermit<ETCH_CHAMBER>>().await?;
                        encode(&effects.apply_resources([request, permit.into()]).await?)?
                    }
                    OverlayMissing::LOGICAL_LABEL => {
                        permission.recv::<OverlayMissing>().await?.to_vec()
                    }
                    label => return Err(ShellError::message(format!("unexpected44 overlay reply {label}"))),
                };
                rie.send::<EtchInspection>(&bytes.as_slice()).await?;
            }
            PatternInputClosed::LOGICAL_LABEL => {
                let status = incoming.recv::<PatternInputClosed>().await?;
                rie.send::<PatternInputClosed>(&status).await?;
                rie.send::<PatternMaterialClosed>(&status).await?;
            }
            EtcherClosed::LOGICAL_LABEL => {
                let status = incoming.recv::<EtcherClosed>().await?;
                rie.send::<EtcherStressClosed>(&status).await?;
                rie.send::<EtcherClosed>(&status).await?;
                rie.send::<EtcherMonitoringClosed>(&status).await?;
                rie.send::<EtcherPowerClosed>(&status).await?;
                rie.send::<EtchReleaseClosed>(&status).await?;
            }
            EtchResidentTransfer::LOGICAL_LABEL => {
                let actual = incoming.recv::<EtchResidentTransfer>().await?;
                if etcher.replace(actual).is_some() {
                    return Err(ShellError::message("duplicate actual50 ownership"));
                }
            }
            ProfileResultClosed::LOGICAL_LABEL => {
                let status = incoming.recv::<ProfileResultClosed>().await?;
                rie.send::<ProfileResultClosed>(&status).await?;
                loop {
                    let incoming = rie.offer().await?;
                    match incoming.label() {
            label if label == MountedWafer::<PATTERN_WAFER>::LOGICAL_LABEL => {
                if let Some(actual) = chamber.take() {
                    // The only unpaired outgoing96 is the genuine final44->33 handback.
                    incoming.send::<MountedWafer<PATTERN_WAFER>>(actual).await?;
                } else {
                    // The actual46 returned from21 through45; no completed marker.
                    chamber = Some(incoming.recv::<MountedWafer<PATTERN_WAFER>>().await?);
                }
            }
            PatternEtch::LOGICAL_LABEL => {
                let request = ResourceReceipt::retain(incoming.recv::<PatternEtch>().await?);
                let args = InstrumentRequest::<PATTERN_ETCH>::try_from(request.as_bytes())?;
                rie.send::<PatternEtch>(&args).await?;
                rie.send::<PatternEtch>(&args).await?;
                let permit = ResourceReceipt::retain(
                    rie.recv::<ChamberPermit<PATTERN_ETCH>>().await?,
                );
                let physical = effects.submit_resources([request, permit])?;
                let result = physical.await;
                let bytes = encode(&result)?;
                if result["success"] == true {
                    rie.send::<PatternLoaded>(&ReviewReply::from_bytes(&bytes)?).await?;
                    // This is the actual85 commit. An older99 cannot overwrite
                    // the latest physical P outcome after this accepted send.
                    actual_pattern_outcome.set(Some(result));
                    let actual = chamber.take().ok_or_else(|| ShellError::message(
                        "Pattern success does not own its actual46"))?;
                    rie.send::<MountedWafer<PATTERN_WAFER>>(actual).await?;
                    // Continue44 while the actual46 is held by21/45. The ordinary
                    // offer above receives that same46 when its real handback arrives.
                } else {
                    let failed = ReviewReply::from_bytes(&bytes)?;
                    rie.send::<PatternFailed>(&failed).await?;
                    // This is the first actual86 commit, matching body70.
                    actual_pattern_outcome.set(Some(result));
                    rie.send::<PatternFailed>(&failed).await?;
                }
            }
            label if label == ChamberPermit::<ETCH_PROFILE>::LOGICAL_LABEL => {
                // The actual70 request reached owned45 before this real permit.
                // Receive it before the original6 offer may transfer actual8.
                let mut permit = ResourceReceipt::retain(
                    incoming.recv::<ChamberPermit<ETCH_PROFILE>>().await?,
                );
                let mut stage = rie.recv::<Loan<STAGE>>().await?;
                loop {
                    // The same guest request was forwarded45->8. These two
                    // actual receipts remain the existing effect-I/O boundary.
                    let request = ResourceReceipt::retain(stage.recv::<Profile>().await?);
                    let arguments = decode(request.as_bytes())?;
                    let result = effects.apply_resources([request, permit]).await?;
                    let bytes = encode(&result)?;
                    if result["success"] == true {
                        let passed = ReviewReply::from_bytes(&bytes)?;
                        rie.send::<ProfilePassed>(&passed).await?;
                        stage.recv::<ProfilePassed>().await?;
                        rie.send::<ProfilePassed>(&passed).await?;
                        let completed = encode(&json!({"arguments": arguments, "result": result}))?;
                        rie.send::<ProfileCompletion>(&completed.as_slice()).await?;
                        rie.send::<ProfileReading>(&bytes.as_slice()).await?;
                        let exposure = rie.recv::<ExposureCompletion>().await?;
                        exposure_completion_receipt(&decode(exposure)?)?;
                        // The actual6 sender retained its1532 offer before
                        // transferring8 here. This is the final real44->6 return.
                        rie.send::<Loan<STAGE>>(stage).await?;
                        break;
                    }
                    let failed = ReviewReply::from_bytes(&bytes)?;
                    rie.send::<ProfileFailed>(&failed).await?;
                    stage.recv::<ProfileFailed>().await?;
                    rie.send::<ProfileFailed>(&failed).await?;
                    rie.send::<ProfileReading>(&bytes.as_slice()).await?;
                    // Retain the actual8 for retry. A fresh received70 request
                    // must produce a new45 permit and a new forwarded8 receipt.
                    permit = ResourceReceipt::retain(
                        rie.recv::<ChamberPermit<ETCH_PROFILE>>().await?,
                    );
                }
            }
            ReactiveEtch::LOGICAL_LABEL => {
                let request = ResourceReceipt::retain(incoming.recv::<ReactiveEtch>().await?);
                let args = InstrumentRequest::<REACTIVE_ION_ETCH>::try_from(request.as_bytes())?;
                rie.send::<ReactiveEtch>(&args).await?;
                let permit = rie.recv::<ChamberPermit<REACTIVE_ION_ETCH>>().await?;
                let result = effects.apply_resources([request, permit.into()]).await?;
                let bytes = encode(&result)?;
                if result["success"] == true {
                    rie.send::<EtchLoaded>(&ReviewReply::from_bytes(&bytes)?).await?;
                    actual_etch_load.set(Some(result));
                    etcher.as_mut().ok_or_else(|| ShellError::message("Etch outcome does not own its actual50"))?.send::<EtchResult>(&bytes.as_slice()).await?;
                    let actual = etcher.take().ok_or_else(|| ShellError::message(
                        "Etch success does not own its actual50"))?;
                    rie.send::<EtchResidentTransfer>(actual).await?;
                    // Rate/Stress own that exact50. Other real44 operations remain
                    // directly available, including the independent photo EOF/96.
                } else {
                    rie.send::<EtchFailed>(&ReviewReply::from_bytes(&bytes)?).await?;
                    actual_etch_load.set(Some(result));
                    etcher.as_mut().ok_or_else(|| ShellError::message("Etch outcome does not own its actual50"))?.send::<EtchResult>(&bytes.as_slice()).await?;
                }
            }
            Uniformity::LOGICAL_LABEL => {
                let request = ResourceReceipt::retain(incoming.recv::<Uniformity>().await?);
                let args = InstrumentRequest::<ETCH_CHAMBER>::try_from(request.as_bytes())?;
                rie.send::<Uniformity>(&args).await?;
                let permission = rie.offer_incoming().await?;
                let bytes = match permission.label() {
                    label if label == ChamberPermit::<ETCH_CHAMBER>::LOGICAL_LABEL => {
                        let permit = permission.recv::<ChamberPermit<ETCH_CHAMBER>>().await?;
                        encode(&effects.apply_resources([request, permit.into()]).await?)?
                    }
                    OverlayMissing::LOGICAL_LABEL => {
                        permission.recv::<OverlayMissing>().await?.to_vec()
                    }
                    label => return Err(ShellError::message(format!("unexpected44 overlay reply {label}"))),
                };
                rie.send::<EtchInspection>(&bytes.as_slice()).await?;
            }
            PatternInputClosed::LOGICAL_LABEL => {
                let status = incoming.recv::<PatternInputClosed>().await?;
                rie.send::<PatternInputClosed>(&status).await?;
                rie.send::<PatternMaterialClosed>(&status).await?;
            }
            EtcherClosed::LOGICAL_LABEL => {
                let status = incoming.recv::<EtcherClosed>().await?;
                rie.send::<EtcherStressClosed>(&status).await?;
                rie.send::<EtcherClosed>(&status).await?;
                rie.send::<EtcherMonitoringClosed>(&status).await?;
                rie.send::<EtcherPowerClosed>(&status).await?;
                rie.send::<EtchReleaseClosed>(&status).await?;
            }
            EtchResidentTransfer::LOGICAL_LABEL => {
                let actual = incoming.recv::<EtchResidentTransfer>().await?;
                if etcher.replace(actual).is_some() {
                    return Err(ShellError::message("duplicate actual50 ownership"));
                }
            }
                        ReferenceChecksClosed::LOGICAL_LABEL => {
                let status = incoming.recv::<ReferenceChecksClosed>().await?;
                rie.send::<ReferenceChecksClosed>(&status).await?;
                            break;
                        }
                        label => return Err(ShellError::message(format!("unexpected44 after ProfileResultClosed: {label}"))),
                    }
                }
                break;
            }
            ReferenceChecksClosed::LOGICAL_LABEL => {
                let status = incoming.recv::<ReferenceChecksClosed>().await?;
                rie.send::<ReferenceChecksClosed>(&status).await?;
                loop {
                    let incoming = rie.offer().await?;
                    match incoming.label() {
            label if label == MountedWafer::<PATTERN_WAFER>::LOGICAL_LABEL => {
                if let Some(actual) = chamber.take() {
                    // The only unpaired outgoing96 is the genuine final44->33 handback.
                    incoming.send::<MountedWafer<PATTERN_WAFER>>(actual).await?;
                } else {
                    // The actual46 returned from21 through45; no completed marker.
                    chamber = Some(incoming.recv::<MountedWafer<PATTERN_WAFER>>().await?);
                }
            }
            PatternEtch::LOGICAL_LABEL => {
                let request = ResourceReceipt::retain(incoming.recv::<PatternEtch>().await?);
                let args = InstrumentRequest::<PATTERN_ETCH>::try_from(request.as_bytes())?;
                rie.send::<PatternEtch>(&args).await?;
                rie.send::<PatternEtch>(&args).await?;
                let permit = ResourceReceipt::retain(
                    rie.recv::<ChamberPermit<PATTERN_ETCH>>().await?,
                );
                let physical = effects.submit_resources([request, permit])?;
                let result = physical.await;
                let bytes = encode(&result)?;
                if result["success"] == true {
                    rie.send::<PatternLoaded>(&ReviewReply::from_bytes(&bytes)?).await?;
                    // This is the actual85 commit. An older99 cannot overwrite
                    // the latest physical P outcome after this accepted send.
                    actual_pattern_outcome.set(Some(result));
                    let actual = chamber.take().ok_or_else(|| ShellError::message(
                        "Pattern success does not own its actual46"))?;
                    rie.send::<MountedWafer<PATTERN_WAFER>>(actual).await?;
                    // Continue44 while the actual46 is held by21/45. The ordinary
                    // offer above receives that same46 when its real handback arrives.
                } else {
                    let failed = ReviewReply::from_bytes(&bytes)?;
                    rie.send::<PatternFailed>(&failed).await?;
                    // This is the first actual86 commit, matching body70.
                    actual_pattern_outcome.set(Some(result));
                    rie.send::<PatternFailed>(&failed).await?;
                }
            }
            label if label == ChamberPermit::<ETCH_PROFILE>::LOGICAL_LABEL => {
                // The actual70 request reached owned45 before this real permit.
                // Receive it before the original6 offer may transfer actual8.
                let mut permit = ResourceReceipt::retain(
                    incoming.recv::<ChamberPermit<ETCH_PROFILE>>().await?,
                );
                let mut stage = rie.recv::<Loan<STAGE>>().await?;
                loop {
                    // The same guest request was forwarded45->8. These two
                    // actual receipts remain the existing effect-I/O boundary.
                    let request = ResourceReceipt::retain(stage.recv::<Profile>().await?);
                    let arguments = decode(request.as_bytes())?;
                    let result = effects.apply_resources([request, permit]).await?;
                    let bytes = encode(&result)?;
                    if result["success"] == true {
                        let passed = ReviewReply::from_bytes(&bytes)?;
                        rie.send::<ProfilePassed>(&passed).await?;
                        stage.recv::<ProfilePassed>().await?;
                        rie.send::<ProfilePassed>(&passed).await?;
                        let completed = encode(&json!({"arguments": arguments, "result": result}))?;
                        rie.send::<ProfileCompletion>(&completed.as_slice()).await?;
                        rie.send::<ProfileReading>(&bytes.as_slice()).await?;
                        let exposure = rie.recv::<ExposureCompletion>().await?;
                        exposure_completion_receipt(&decode(exposure)?)?;
                        // The actual6 sender retained its1532 offer before
                        // transferring8 here. This is the final real44->6 return.
                        rie.send::<Loan<STAGE>>(stage).await?;
                        break;
                    }
                    let failed = ReviewReply::from_bytes(&bytes)?;
                    rie.send::<ProfileFailed>(&failed).await?;
                    stage.recv::<ProfileFailed>().await?;
                    rie.send::<ProfileFailed>(&failed).await?;
                    rie.send::<ProfileReading>(&bytes.as_slice()).await?;
                    // Retain the actual8 for retry. A fresh received70 request
                    // must produce a new45 permit and a new forwarded8 receipt.
                    permit = ResourceReceipt::retain(
                        rie.recv::<ChamberPermit<ETCH_PROFILE>>().await?,
                    );
                }
            }
            ReactiveEtch::LOGICAL_LABEL => {
                let request = ResourceReceipt::retain(incoming.recv::<ReactiveEtch>().await?);
                let args = InstrumentRequest::<REACTIVE_ION_ETCH>::try_from(request.as_bytes())?;
                rie.send::<ReactiveEtch>(&args).await?;
                let permit = rie.recv::<ChamberPermit<REACTIVE_ION_ETCH>>().await?;
                let result = effects.apply_resources([request, permit.into()]).await?;
                let bytes = encode(&result)?;
                if result["success"] == true {
                    rie.send::<EtchLoaded>(&ReviewReply::from_bytes(&bytes)?).await?;
                    actual_etch_load.set(Some(result));
                    etcher.as_mut().ok_or_else(|| ShellError::message("Etch outcome does not own its actual50"))?.send::<EtchResult>(&bytes.as_slice()).await?;
                    let actual = etcher.take().ok_or_else(|| ShellError::message(
                        "Etch success does not own its actual50"))?;
                    rie.send::<EtchResidentTransfer>(actual).await?;
                    // Rate/Stress own that exact50. Other real44 operations remain
                    // directly available, including the independent photo EOF/96.
                } else {
                    rie.send::<EtchFailed>(&ReviewReply::from_bytes(&bytes)?).await?;
                    actual_etch_load.set(Some(result));
                    etcher.as_mut().ok_or_else(|| ShellError::message("Etch outcome does not own its actual50"))?.send::<EtchResult>(&bytes.as_slice()).await?;
                }
            }
            Uniformity::LOGICAL_LABEL => {
                let request = ResourceReceipt::retain(incoming.recv::<Uniformity>().await?);
                let args = InstrumentRequest::<ETCH_CHAMBER>::try_from(request.as_bytes())?;
                rie.send::<Uniformity>(&args).await?;
                let permission = rie.offer_incoming().await?;
                let bytes = match permission.label() {
                    label if label == ChamberPermit::<ETCH_CHAMBER>::LOGICAL_LABEL => {
                        let permit = permission.recv::<ChamberPermit<ETCH_CHAMBER>>().await?;
                        encode(&effects.apply_resources([request, permit.into()]).await?)?
                    }
                    OverlayMissing::LOGICAL_LABEL => {
                        permission.recv::<OverlayMissing>().await?.to_vec()
                    }
                    label => return Err(ShellError::message(format!("unexpected44 overlay reply {label}"))),
                };
                rie.send::<EtchInspection>(&bytes.as_slice()).await?;
            }
            PatternInputClosed::LOGICAL_LABEL => {
                let status = incoming.recv::<PatternInputClosed>().await?;
                rie.send::<PatternInputClosed>(&status).await?;
                rie.send::<PatternMaterialClosed>(&status).await?;
            }
            EtcherClosed::LOGICAL_LABEL => {
                let status = incoming.recv::<EtcherClosed>().await?;
                rie.send::<EtcherStressClosed>(&status).await?;
                rie.send::<EtcherClosed>(&status).await?;
                rie.send::<EtcherMonitoringClosed>(&status).await?;
                rie.send::<EtcherPowerClosed>(&status).await?;
                rie.send::<EtchReleaseClosed>(&status).await?;
            }
            EtchResidentTransfer::LOGICAL_LABEL => {
                let actual = incoming.recv::<EtchResidentTransfer>().await?;
                if etcher.replace(actual).is_some() {
                    return Err(ShellError::message("duplicate actual50 ownership"));
                }
            }
                        ProfileResultClosed::LOGICAL_LABEL => {
                let status = incoming.recv::<ProfileResultClosed>().await?;
                rie.send::<ProfileResultClosed>(&status).await?;
                            break;
                        }
                        label => return Err(ShellError::message(format!("unexpected44 after ReferenceChecksClosed: {label}"))),
                    }
                }
                break;
            }
            label => return Err(ShellError::message(format!("unexpected shared44 input {label}"))),
        }
    }
    // Both real EOFs dominate the last chamber work in the source. These checks
    // account for actual owned values, and do not grant any protocol operation.
    if chamber.is_some() {
        return Err(ShellError::message("44 closed before its actual final46 handback"));
    }
    let etcher = etcher.ok_or_else(|| ShellError::message(
        "44 closed before its actual50 return"))?;
    Ok::<_, ShellError>((rie, etcher))
}
;

// Direct MONITOR40/Sensor38 physical owner. Both values are the actual
// bootstrap39 receipts;38 is returned on the final genuine188 service EOF.
        async {
            let mut meter = monitor_input;
            let mut instrument = meter_instrument;
            loop {
                let request = meter.offer_incoming().await?;
                match request.label() {
                    EXPOSURE_DOSE => {
                        let mounted = request.recv::<MonitorRequest<EXPOSURE_DOSE>>().await?;
                        let args =
                            InstrumentRequest::<EXPOSURE_DOSE>::try_from(mounted.as_bytes())?;
                        instrument
                            .send::<MonitorRequest<EXPOSURE_DOSE>>(&args)
                            .await?;
                        let permit = instrument.recv::<SensorPermit<EXPOSURE_DOSE>>().await?;
                        let result = effects
                            .apply_resources([mounted.into(), permit.into()])
                            .await?;
                        let bytes = encode(&result)?;
                        instrument.send::<SampleResult>(&bytes.as_slice()).await?;
                        meter
                            .send::<DoseCompletion>(&bytes.as_slice())
                            .await?;
                        // The typed77/78 receipt belongs to real STEP6. Public
                        // Dose publishes these same actual physical bytes and
                        // is independent of that private calibration receive.
                        meter
                            .send::<MonitorReading<EXPOSURE_DOSE>>(&bytes.as_slice())
                            .await?;
                    }
                    ETCH_ENDPOINT => {
                        let mounted = request.recv::<MonitorRequest<ETCH_ENDPOINT>>().await?;
                        let args =
                            InstrumentRequest::<ETCH_ENDPOINT>::try_from(mounted.as_bytes())?;
                        instrument
                            .send::<MonitorRequest<ETCH_ENDPOINT>>(&args)
                            .await?;
                        let permit = instrument.recv::<SensorPermit<ETCH_ENDPOINT>>().await?;
                        let result = effects
                            .apply_resources([mounted.into(), permit.into()])
                            .await?;
                        let bytes = encode(&result)?;
                        instrument.send::<SampleResult>(&bytes.as_slice()).await?;
                        meter.send::<MonitorReading<ETCH_ENDPOINT>>(&bytes.as_slice()).await?;
                        let reported = if result["success"] == true {
                            meter.recv::<EndpointPassed>().await?.to_vec()
                        } else {
                            meter.recv::<EndpointFailed>().await?.to_vec()
                        };
                        if reported != bytes {
                            return Err(ShellError::message(
                                "Endpoint acknowledgement differs from the actual physical result"));
                        }
                        meter
                            .send::<MonitorReading<ETCH_ENDPOINT>>(&reported.as_slice())
                            .await?;
                    }
                    DEPOSITION_RATE => {
                        let args = InstrumentRequest::<DEPOSITION_RATE>::try_from(
                            request.recv::<Rate>().await?.as_bytes(),
                        )?;
                        instrument
                            .send::<MonitorRequest<DEPOSITION_RATE>>(&args)
                            .await?;
                        let permit = InstrumentRequest::<DEPOSITION_RATE>::try_from(
                            instrument
                                .recv::<SensorPermit<DEPOSITION_RATE>>()
                                .await?
                                .as_bytes(),
                        )?;
                        meter.send::<SensorPermit<DEPOSITION_RATE>>(&permit).await?;
                        let reported = meter.offer().await?;
                        let result = match reported.label() {
                            RatePassed::LOGICAL_LABEL => {
                                reported.recv::<RatePassed>().await?.to_vec()
                            }
                            _ => reported.recv::<RateFailed>().await?.to_vec(),
                        };
                        instrument.send::<SampleResult>(&result.as_slice()).await?;
                    }
                    ETCH_RATE => {
                        let mounted = request.recv::<MonitorRequest<ETCH_RATE>>().await?;
                        instrument
                            .send::<MonitorRequest<ETCH_RATE>>(&mounted.as_bytes().try_into()?)
                            .await?;
                        let permit = instrument.recv::<SensorPermit<ETCH_RATE>>().await?;
                        let result = effects
                            .apply_resources([mounted.into(), permit.into()])
                            .await?;
                        let bytes = encode(&result)?;
                        instrument.send::<SampleResult>(&bytes.as_slice()).await?;
                        meter
                            .send::<MonitorReading<ETCH_RATE>>(&bytes.as_slice())
                            .await?;
                        let reported = if result["success"] == true {
                            meter.recv::<EtchRatePassed>().await?.to_vec()
                        } else {
                            meter.recv::<EtchRateFailed>().await?.to_vec()
                        };
                        meter
                            .send::<MonitorReading<ETCH_RATE>>(&reported.as_slice())
                            .await?;
                    }
                    EtcherMonitoringClosed::LOGICAL_LABEL => {
                        request.recv::<EtcherMonitoringClosed>().await?;
                    }
                    ValidationClosed::LOGICAL_LABEL => {
                        request.recv::<ValidationClosed>().await?;
                    }
                    CrossReference::LOGICAL_LABEL => {
                        let sample = request.recv::<CrossReference>().await?;
                        instrument
                            .send::<CrossReference>(&sample.as_bytes().try_into()?)
                            .await?;
                        let permit = instrument.recv::<SensorPermit<MONITOR>>().await?;
                        let bytes = encode(
                            &effects
                                .apply_resources([sample.into(), permit.into()])
                                .await?,
                        )?;
                        instrument.send::<SampleResult>(&bytes.as_slice()).await?;
                        meter
                            .send::<CrossReferenceResult>(&bytes.as_slice())
                            .await?;
                    }
                    FileExit::LOGICAL_LABEL => {
                        // Each actual A request ends one real Rate visit.
                        request.recv::<FileExit>().await?;
                    }
                    ProbeInputClosed::LOGICAL_LABEL => {
                        request.recv::<ProbeInputClosed>().await?;
                    }
                    DoseResultClosed::LOGICAL_LABEL => {
                        // The source places188 after all real sensor clients,
                        // including validation, Pattern and Etch, have closed.
                        let status = request.recv::<DoseResultClosed>().await?;
                        meter.send::<DoseResultClosed>(&status).await?;
                        meter.send::<Loan<METER>>(instrument).await?;
                        break;
                    }
                    CrossReferenceFailed::LOGICAL_LABEL => {
                        let bytes = request.recv::<CrossReferenceFailed>().await?.to_vec();
                        meter
                            .send::<CrossReferenceResult>(&bytes.as_slice())
                            .await?;
                    }
                    label => {
                        return Err(ShellError::message(format!(
                            "unexpected meter request {label}"
                        )));
                    }
                }
            }
            Ok::<_, ShellError>(meter)
        };

// Inline SENSOR37 body after bootstrap39 has sent the actual35 and38.
// Return the received38 with SENSOR37 at the active-work join. Actual35/40
// handbacks belong to the outer handback scope; this child must not await them.
// MONITOR21 is an independent sibling at this same physical actor. Its actual
// final37->11 handback follows the outer37 receive of the existing Probe35.
async move {
    let returned_meter = loop {
        let next = sensor.offer_incoming().await?;
        match next.label() {
            label if label == Loan::<METER>::LOGICAL_LABEL => {
                break next.recv::<Loan<METER>>().await?;
            }
            EXPOSURE_DOSE => {
                let mounted = next.recv::<MonitorRequest<EXPOSURE_DOSE>>().await?;
                let args = InstrumentRequest::<EXPOSURE_DOSE>::try_from(mounted.as_bytes())?;
                sensor.send::<SensorPermit<EXPOSURE_DOSE>>(&args).await?;
            }
            ETCH_ENDPOINT => {
                let mounted = next.recv::<MonitorRequest<ETCH_ENDPOINT>>().await?;
                let args = InstrumentRequest::<ETCH_ENDPOINT>::try_from(mounted.as_bytes())?;
                sensor.send::<SensorPermit<ETCH_ENDPOINT>>(&args).await?;
            }
            DEPOSITION_RATE => {
                let mounted = next.recv::<MonitorRequest<DEPOSITION_RATE>>().await?;
                let args = InstrumentRequest::<DEPOSITION_RATE>::try_from(mounted.as_bytes())?;
                sensor.send::<SensorPermit<DEPOSITION_RATE>>(&args).await?;
            }
            ETCH_RATE => {
                let mounted = next.recv::<MonitorRequest<ETCH_RATE>>().await?;
                let args = InstrumentRequest::<ETCH_RATE>::try_from(mounted.as_bytes())?;
                sensor.send::<SensorPermit<ETCH_RATE>>(&args).await?;
            }
            CrossReference::LOGICAL_LABEL => {
                let mounted = next.recv::<CrossReference>().await?;
                let args = InstrumentRequest::<MONITOR>::try_from(mounted.as_bytes())?;
                sensor.send::<SensorPermit<MONITOR>>(&args).await?;
            }
            label => return Err(ShellError::message(format!("unexpected sensor input {label}"))),
        }
        sensor.recv::<SampleResult>().await?;
    };
    Ok::<_, ShellError>((sensor, returned_meter))
};

// Four direct result services from the105-condition131 phase02 native fixture.
// Direct exposed receiver131 phase02. Candidate; component validation required.
// Genuine incoming EOF chooses the remaining literal receive loop. The two
// statuses are actual payloads; no presence flag authorizes completion.
async move {
    use hibana_wasip1_runtime::choreofs::ChoreoFsRequest;
    let mut data = exposure_result_data;
    let mut unread = std::collections::VecDeque::<Vec<u8>>::new();
    let mut requested: Option<hibana_wasip1_runtime::protocol::FdReadReq> = None;
    let (producer_status, reader_status) = loop {
        let next = data.offer_incoming().await?;
        match next.label() {
            ExposurePublication::LOGICAL_LABEL => {
                unread.push_back(next.recv::<ExposurePublication>().await?.to_vec());
            }
            ReadExposed::LOGICAL_LABEL => {
                let actual = hibana_wasip1_runtime::protocol::FdReadReq::request(
                    &next.recv::<ReadExposed>().await?);
                if actual.0.fd() != 4 || actual.0.max_len() == 0 {
                    return Err(ShellError::message("exposed requires its actual nonzero fd4 read"));
                }
                if requested.replace(actual).is_some() {
                    return Err(ShellError::message("a second actual fd_read arrived before its reply"));
                }
            }
            ExposureResultClosed::LOGICAL_LABEL => {
                let producer_status = next.recv::<ExposureResultClosed>().await?;
                // A previously accepted real read receives data or empty EOF.
                if requested.take().is_some() {
                    let bytes = unread.pop_front().unwrap_or_default();
                    data.send::<Exposed>(&bytes.as_slice()).await?;
                }
                let reader_status = loop {
                    let next = data.offer_incoming().await?;
                    match next.label() {
                        ReadExposed::LOGICAL_LABEL => {
                            let actual = hibana_wasip1_runtime::protocol::FdReadReq::request(
                                &next.recv::<ReadExposed>().await?);
                            if actual.0.fd() != 4 || actual.0.max_len() == 0 {
                                return Err(ShellError::message("exposed requires its actual nonzero fd4 read"));
                            }
                            let bytes = unread.pop_front().unwrap_or_default();
                            data.send::<Exposed>(&bytes.as_slice()).await?;
                        }
                        PublishedReaderClosed::LOGICAL_LABEL => {
                            break next.recv::<PublishedReaderClosed>().await?;
                        }
                        label => return Err(ShellError::message(format!(
                            "unexpected exposed input after actual producer EOF: {label}"))),
                    }
                };
                break (producer_status, reader_status);
            }
            PublishedReaderClosed::LOGICAL_LABEL => {
                let reader_status = next.recv::<PublishedReaderClosed>().await?;
                if requested.is_some() {
                    return Err(ShellError::message("actual reader closed before its accepted read reply"));
                }
                unread.clear();
                let producer_status = loop {
                    let next = data.offer_incoming().await?;
                    match next.label() {
                        ExposurePublication::LOGICAL_LABEL => { next.recv::<ExposurePublication>().await?; }
                        ExposureResultClosed::LOGICAL_LABEL => {
                            break next.recv::<ExposureResultClosed>().await?;
                        }
                        label => return Err(ShellError::message(format!(
                            "unexpected exposed input after actual reader EOF: {label}"))),
                    }
                };
                break (producer_status, reader_status);
            }
            label => return Err(ShellError::message(format!("unexpected exposed data input {label}"))),
        }
        if requested.is_some() && !unread.is_empty() {
            let bytes = unread.pop_front().expect("actual buffered result");
            data.send::<Exposed>(&bytes.as_slice()).await?;
            requested.take();
        }
    };
    if producer_status != reader_status {
        return Err(ShellError::message("producer and reader carry different actual guest Exit statuses"));
    }
    // Both genuine receives completed structurally; source still checks this send.
    data.send::<ExposureResultClosed>(&producer_status).await?;
    Ok::<_, ShellError>(data)
};

// Direct dose receiver131 phase02. Candidate; component validation required.
// Genuine incoming EOF chooses the remaining literal receive loop. The two
// statuses are actual payloads; no presence flag authorizes completion.
async move {
    use hibana_wasip1_runtime::choreofs::ChoreoFsRequest;
    let mut data = dose_result_data;
    let mut unread = std::collections::VecDeque::<Vec<u8>>::new();
    let mut requested: Option<hibana_wasip1_runtime::protocol::FdReadReq> = None;
    let (producer_status, reader_status) = loop {
        let next = data.offer_incoming().await?;
        match next.label() {
            MonitorReading::<EXPOSURE_DOSE>::LOGICAL_LABEL => {
                unread.push_back(next.recv::<MonitorReading<EXPOSURE_DOSE>>().await?.to_vec());
            }
            ReadDose::LOGICAL_LABEL => {
                let actual = hibana_wasip1_runtime::protocol::FdReadReq::request(
                    &next.recv::<ReadDose>().await?);
                if actual.0.fd() != 5 || actual.0.max_len() == 0 {
                    return Err(ShellError::message("dose requires its actual nonzero fd5 read"));
                }
                if requested.replace(actual).is_some() {
                    return Err(ShellError::message("a second actual fd_read arrived before its reply"));
                }
            }
            DoseResultClosed::LOGICAL_LABEL => {
                let producer_status = next.recv::<DoseResultClosed>().await?;
                // A previously accepted real read receives data or empty EOF.
                if requested.take().is_some() {
                    let bytes = unread.pop_front().unwrap_or_default();
                    data.send::<MonitorReading<EXPOSURE_DOSE>>(&bytes.as_slice()).await?;
                }
                let reader_status = loop {
                    let next = data.offer_incoming().await?;
                    match next.label() {
                        ReadDose::LOGICAL_LABEL => {
                            let actual = hibana_wasip1_runtime::protocol::FdReadReq::request(
                                &next.recv::<ReadDose>().await?);
                            if actual.0.fd() != 5 || actual.0.max_len() == 0 {
                                return Err(ShellError::message("dose requires its actual nonzero fd5 read"));
                            }
                            let bytes = unread.pop_front().unwrap_or_default();
                            data.send::<MonitorReading<EXPOSURE_DOSE>>(&bytes.as_slice()).await?;
                        }
                        PublishedReaderClosed::LOGICAL_LABEL => {
                            break next.recv::<PublishedReaderClosed>().await?;
                        }
                        label => return Err(ShellError::message(format!(
                            "unexpected dose input after actual producer EOF: {label}"))),
                    }
                };
                break (producer_status, reader_status);
            }
            PublishedReaderClosed::LOGICAL_LABEL => {
                let reader_status = next.recv::<PublishedReaderClosed>().await?;
                if requested.is_some() {
                    return Err(ShellError::message("actual reader closed before its accepted read reply"));
                }
                unread.clear();
                let producer_status = loop {
                    let next = data.offer_incoming().await?;
                    match next.label() {
                        MonitorReading::<EXPOSURE_DOSE>::LOGICAL_LABEL => { next.recv::<MonitorReading<EXPOSURE_DOSE>>().await?; }
                        DoseResultClosed::LOGICAL_LABEL => {
                            break next.recv::<DoseResultClosed>().await?;
                        }
                        label => return Err(ShellError::message(format!(
                            "unexpected dose input after actual reader EOF: {label}"))),
                    }
                };
                break (producer_status, reader_status);
            }
            label => return Err(ShellError::message(format!("unexpected dose data input {label}"))),
        }
        if requested.is_some() && !unread.is_empty() {
            let bytes = unread.pop_front().expect("actual buffered result");
            data.send::<MonitorReading<EXPOSURE_DOSE>>(&bytes.as_slice()).await?;
            requested.take();
        }
    };
    if producer_status != reader_status {
        return Err(ShellError::message("producer and reader carry different actual guest Exit statuses"));
    }
    // Both genuine receives completed structurally; source still checks this send.
    data.send::<DoseResultClosed>(&producer_status).await?;
    Ok::<_, ShellError>(data)
};

// Direct profile receiver131 phase02. Candidate; component validation required.
// Genuine incoming EOF chooses the remaining literal receive loop. The two
// statuses are actual payloads; no presence flag authorizes completion.
async move {
    use hibana_wasip1_runtime::choreofs::ChoreoFsRequest;
    let mut data = profile_result_data;
    let mut unread = std::collections::VecDeque::<Vec<u8>>::new();
    let mut requested: Option<hibana_wasip1_runtime::protocol::FdReadReq> = None;
    let (producer_status, reader_status) = loop {
        let next = data.offer_incoming().await?;
        match next.label() {
            ProfileReading::LOGICAL_LABEL => {
                unread.push_back(next.recv::<ProfileReading>().await?.to_vec());
            }
            ReadProfile::LOGICAL_LABEL => {
                let actual = hibana_wasip1_runtime::protocol::FdReadReq::request(
                    &next.recv::<ReadProfile>().await?);
                if actual.0.fd() != 6 || actual.0.max_len() == 0 {
                    return Err(ShellError::message("profile requires its actual nonzero fd6 read"));
                }
                if requested.replace(actual).is_some() {
                    return Err(ShellError::message("a second actual fd_read arrived before its reply"));
                }
            }
            ProfileResultClosed::LOGICAL_LABEL => {
                let producer_status = next.recv::<ProfileResultClosed>().await?;
                // A previously accepted real read receives data or empty EOF.
                if requested.take().is_some() {
                    let bytes = unread.pop_front().unwrap_or_default();
                    data.send::<ProfileReading>(&bytes.as_slice()).await?;
                }
                let reader_status = loop {
                    let next = data.offer_incoming().await?;
                    match next.label() {
                        ReadProfile::LOGICAL_LABEL => {
                            let actual = hibana_wasip1_runtime::protocol::FdReadReq::request(
                                &next.recv::<ReadProfile>().await?);
                            if actual.0.fd() != 6 || actual.0.max_len() == 0 {
                                return Err(ShellError::message("profile requires its actual nonzero fd6 read"));
                            }
                            let bytes = unread.pop_front().unwrap_or_default();
                            data.send::<ProfileReading>(&bytes.as_slice()).await?;
                        }
                        PublishedReaderClosed::LOGICAL_LABEL => {
                            break next.recv::<PublishedReaderClosed>().await?;
                        }
                        label => return Err(ShellError::message(format!(
                            "unexpected profile input after actual producer EOF: {label}"))),
                    }
                };
                break (producer_status, reader_status);
            }
            PublishedReaderClosed::LOGICAL_LABEL => {
                let reader_status = next.recv::<PublishedReaderClosed>().await?;
                if requested.is_some() {
                    return Err(ShellError::message("actual reader closed before its accepted read reply"));
                }
                unread.clear();
                let producer_status = loop {
                    let next = data.offer_incoming().await?;
                    match next.label() {
                        ProfileReading::LOGICAL_LABEL => { next.recv::<ProfileReading>().await?; }
                        ProfileResultClosed::LOGICAL_LABEL => {
                            break next.recv::<ProfileResultClosed>().await?;
                        }
                        label => return Err(ShellError::message(format!(
                            "unexpected profile input after actual reader EOF: {label}"))),
                    }
                };
                break (producer_status, reader_status);
            }
            label => return Err(ShellError::message(format!("unexpected profile data input {label}"))),
        }
        if requested.is_some() && !unread.is_empty() {
            let bytes = unread.pop_front().expect("actual buffered result");
            data.send::<ProfileReading>(&bytes.as_slice()).await?;
            requested.take();
        }
    };
    if producer_status != reader_status {
        return Err(ShellError::message("producer and reader carry different actual guest Exit statuses"));
    }
    // Both genuine receives completed structurally; source still checks this send.
    data.send::<ProfileResultClosed>(&producer_status).await?;
    Ok::<_, ShellError>(data)
};

// Direct grown78 receiver: public EOF follows its producer and DEP reader.
// Uncompiled isolated replacement; film material service keeps the same actual78.
// Each genuine EOF enters the literal remaining receive loop; no runtime
// closure mask, completion counter or EOF Option authorizes termination.
async {
    use hibana_wasip1_runtime::choreofs::ChoreoFsRequest;
    use hibana_wasip1_runtime::protocol::FdReadReq;
    let mut data = grown_data;
    let mut public_contents = std::collections::VecDeque::<Vec<u8>>::new();
    let mut public_request: Option<hibana_wasip1_runtime::protocol::FdReadReq> = None;
    let mut material_contents = std::collections::VecDeque::<Vec<u8>>::new();
    let mut material_request: Option<()> = None;
    let _producer_status = loop {
        let next = data.offer_incoming().await?;
        match next.label() {
            GrowthCompletion::LOGICAL_LABEL => {
                let bytes = next.recv::<GrowthCompletion>().await?.to_vec();
                actual_growth_data.set(Some(decode(&bytes)?));
                public_contents.push_back(bytes.clone());
                material_contents.push_back(bytes.clone());
            }
            GrownClosed::LOGICAL_LABEL => {
                let producer_status = next.recv::<GrownClosed>().await?;
                if public_request.take().is_some() {
                    if let Some(bytes) = public_contents.pop_front() {
                        data.send::<Grown>(&bytes.as_slice()).await?;
                    } else {
                        data.send::<Grown>(&&[][..]).await?;
                    }
                }
                if material_request.take().is_some() {
                    if let Some(bytes) = material_contents.pop_front() {
                        data.send::<GrowthMaterial>(&bytes.as_slice()).await?;
                    } else {
                        data.send::<GrowthMaterialClosed>(&producer_status).await?;
                    }
                }
                break loop {
                    let next = data.offer_incoming().await?;
                    match next.label() {
                        ReadGrown::LOGICAL_LABEL => {
                            let actual_request = FdReadReq::request(&next.recv::<ReadGrown>().await?);
                            let _actual_request = actual_request;
                            if let Some(bytes) = public_contents.pop_front() {
                                data.send::<Grown>(&bytes.as_slice()).await?;
                            } else {
                                data.send::<Grown>(&&[][..]).await?;
                            }
                        }
                        GrownReaderClosed::LOGICAL_LABEL => {
                            let _actual_reader_status = next.recv::<GrownReaderClosed>().await?;
                            if public_request.is_some() {
                                return Err(ShellError::message("actual public reader closed before its accepted reply"));
                            }
                            public_contents.clear();
                            // Actual producer192 and DEP reader197 are both received.
                            data.send::<GrownClosed>(&producer_status).await?;
                            break loop {
                                let next = data.offer_incoming().await?;
                                match next.label() {
                                    MaterialRead::LOGICAL_LABEL => {
                                        next.recv::<MaterialRead>().await?;
                                        if let Some(bytes) = material_contents.pop_front() {
                                            data.send::<GrowthMaterial>(&bytes.as_slice()).await?;
                                        } else {
                                            data.send::<GrowthMaterialClosed>(&producer_status).await?;
                                        }
                                    }
                                    FilmGrowthClosed::LOGICAL_LABEL => {
                                        let _actual_reader_status = next.recv::<FilmGrowthClosed>().await?;
                                        if material_request.is_some() {
                                            return Err(ShellError::message("actual material reader closed before its accepted reply"));
                                        }
                                        material_contents.clear();
                                        break producer_status;
                                    }
                                    label => return Err(ShellError::message(format!(
                                        "unexpected actual grown78 input {label}"))),
                                }
                            };
                        }
                        MaterialRead::LOGICAL_LABEL => {
                            next.recv::<MaterialRead>().await?;
                            if let Some(bytes) = material_contents.pop_front() {
                                data.send::<GrowthMaterial>(&bytes.as_slice()).await?;
                            } else {
                                data.send::<GrowthMaterialClosed>(&producer_status).await?;
                            }
                        }
                        FilmGrowthClosed::LOGICAL_LABEL => {
                            let _actual_reader_status = next.recv::<FilmGrowthClosed>().await?;
                            if material_request.is_some() {
                                return Err(ShellError::message("actual material reader closed before its accepted reply"));
                            }
                            material_contents.clear();
                            break loop {
                                let next = data.offer_incoming().await?;
                                match next.label() {
                                    ReadGrown::LOGICAL_LABEL => {
                                        let actual_request = FdReadReq::request(&next.recv::<ReadGrown>().await?);
                                        let _actual_request = actual_request;
                                        if let Some(bytes) = public_contents.pop_front() {
                                            data.send::<Grown>(&bytes.as_slice()).await?;
                                        } else {
                                            data.send::<Grown>(&&[][..]).await?;
                                        }
                                    }
                                    GrownReaderClosed::LOGICAL_LABEL => {
                                        let _actual_reader_status = next.recv::<GrownReaderClosed>().await?;
                                        if public_request.is_some() {
                                            return Err(ShellError::message("actual public reader closed before its accepted reply"));
                                        }
                                        public_contents.clear();
                                        data.send::<GrownClosed>(&producer_status).await?;
                                        break producer_status;
                                    }
                                    label => return Err(ShellError::message(format!(
                                        "unexpected actual grown78 input {label}"))),
                                }
                            };
                        }
                        label => return Err(ShellError::message(format!(
                            "unexpected actual grown78 input {label}"))),
                    }
                };
            }
            ReadGrown::LOGICAL_LABEL => {
                let actual_request = FdReadReq::request(&next.recv::<ReadGrown>().await?);
                if public_request.replace(actual_request).is_some() {
                    return Err(ShellError::message("a second actual public read arrived before its reply"));
                }
            }
            GrownReaderClosed::LOGICAL_LABEL => {
                let _actual_reader_status = next.recv::<GrownReaderClosed>().await?;
                if public_request.is_some() {
                    return Err(ShellError::message("actual public reader closed before its accepted reply"));
                }
                public_contents.clear();
                break loop {
                    let next = data.offer_incoming().await?;
                    match next.label() {
                        GrowthCompletion::LOGICAL_LABEL => {
                            let bytes = next.recv::<GrowthCompletion>().await?.to_vec();
                            actual_growth_data.set(Some(decode(&bytes)?));
                            material_contents.push_back(bytes.clone());
                        }
                        GrownClosed::LOGICAL_LABEL => {
                            let producer_status = next.recv::<GrownClosed>().await?;
                            // DEP reader197 arrived first; do not wait for film251.
                            data.send::<GrownClosed>(&producer_status).await?;
                            if material_request.take().is_some() {
                                if let Some(bytes) = material_contents.pop_front() {
                                    data.send::<GrowthMaterial>(&bytes.as_slice()).await?;
                                } else {
                                    data.send::<GrowthMaterialClosed>(&producer_status).await?;
                                }
                            }
                            break loop {
                                let next = data.offer_incoming().await?;
                                match next.label() {
                                    MaterialRead::LOGICAL_LABEL => {
                                        next.recv::<MaterialRead>().await?;
                                        if let Some(bytes) = material_contents.pop_front() {
                                            data.send::<GrowthMaterial>(&bytes.as_slice()).await?;
                                        } else {
                                            data.send::<GrowthMaterialClosed>(&producer_status).await?;
                                        }
                                    }
                                    FilmGrowthClosed::LOGICAL_LABEL => {
                                        let _actual_reader_status = next.recv::<FilmGrowthClosed>().await?;
                                        if material_request.is_some() {
                                            return Err(ShellError::message("actual material reader closed before its accepted reply"));
                                        }
                                        material_contents.clear();
                                        break producer_status;
                                    }
                                    label => return Err(ShellError::message(format!(
                                        "unexpected actual grown78 input {label}"))),
                                }
                            };
                        }
                        MaterialRead::LOGICAL_LABEL => {
                            next.recv::<MaterialRead>().await?;
                            if material_request.replace(()).is_some() {
                                return Err(ShellError::message("a second actual material read arrived before its reply"));
                            }
                        }
                        FilmGrowthClosed::LOGICAL_LABEL => {
                            let _actual_reader_status = next.recv::<FilmGrowthClosed>().await?;
                            if material_request.is_some() {
                                return Err(ShellError::message("actual material reader closed before its accepted reply"));
                            }
                            material_contents.clear();
                            break loop {
                                let next = data.offer_incoming().await?;
                                match next.label() {
                                    GrowthCompletion::LOGICAL_LABEL => {
                                        let bytes = next.recv::<GrowthCompletion>().await?.to_vec();
                                        actual_growth_data.set(Some(decode(&bytes)?));
                                    }
                                    GrownClosed::LOGICAL_LABEL => {
                                        let producer_status = next.recv::<GrownClosed>().await?;
                                        data.send::<GrownClosed>(&producer_status).await?;
                                        break producer_status;
                                    }
                                    label => return Err(ShellError::message(format!(
                                        "unexpected actual grown78 input {label}"))),
                                }
                            };
                        }
                        label => return Err(ShellError::message(format!(
                            "unexpected actual grown78 input {label}"))),
                    }
                    if material_request.is_some() && !material_contents.is_empty() {
                        let bytes = material_contents.pop_front().expect("actual received FIFO data");
                        data.send::<GrowthMaterial>(&bytes.as_slice()).await?;
                        material_request.take();
                    }
                };
            }
            MaterialRead::LOGICAL_LABEL => {
                next.recv::<MaterialRead>().await?;
                if material_request.replace(()).is_some() {
                    return Err(ShellError::message("a second actual material read arrived before its reply"));
                }
            }
            FilmGrowthClosed::LOGICAL_LABEL => {
                let _actual_reader_status = next.recv::<FilmGrowthClosed>().await?;
                if material_request.is_some() {
                    return Err(ShellError::message("actual material reader closed before its accepted reply"));
                }
                material_contents.clear();
                break loop {
                    let next = data.offer_incoming().await?;
                    match next.label() {
                        GrowthCompletion::LOGICAL_LABEL => {
                            let bytes = next.recv::<GrowthCompletion>().await?.to_vec();
                            actual_growth_data.set(Some(decode(&bytes)?));
                            public_contents.push_back(bytes.clone());
                        }
                        GrownClosed::LOGICAL_LABEL => {
                            let producer_status = next.recv::<GrownClosed>().await?;
                            if public_request.take().is_some() {
                                if let Some(bytes) = public_contents.pop_front() {
                                    data.send::<Grown>(&bytes.as_slice()).await?;
                                } else {
                                    data.send::<Grown>(&&[][..]).await?;
                                }
                            }
                            break loop {
                                let next = data.offer_incoming().await?;
                                match next.label() {
                                    ReadGrown::LOGICAL_LABEL => {
                                        let actual_request = FdReadReq::request(&next.recv::<ReadGrown>().await?);
                                        let _actual_request = actual_request;
                                        if let Some(bytes) = public_contents.pop_front() {
                                            data.send::<Grown>(&bytes.as_slice()).await?;
                                        } else {
                                            data.send::<Grown>(&&[][..]).await?;
                                        }
                                    }
                                    GrownReaderClosed::LOGICAL_LABEL => {
                                        let _actual_reader_status = next.recv::<GrownReaderClosed>().await?;
                                        if public_request.is_some() {
                                            return Err(ShellError::message("actual public reader closed before its accepted reply"));
                                        }
                                        public_contents.clear();
                                        data.send::<GrownClosed>(&producer_status).await?;
                                        break producer_status;
                                    }
                                    label => return Err(ShellError::message(format!(
                                        "unexpected actual grown78 input {label}"))),
                                }
                            };
                        }
                        ReadGrown::LOGICAL_LABEL => {
                            let actual_request = FdReadReq::request(&next.recv::<ReadGrown>().await?);
                            if public_request.replace(actual_request).is_some() {
                                return Err(ShellError::message("a second actual public read arrived before its reply"));
                            }
                        }
                        GrownReaderClosed::LOGICAL_LABEL => {
                            let _actual_reader_status = next.recv::<GrownReaderClosed>().await?;
                            if public_request.is_some() {
                                return Err(ShellError::message("actual public reader closed before its accepted reply"));
                            }
                            public_contents.clear();
                            break loop {
                                let next = data.offer_incoming().await?;
                                match next.label() {
                                    GrowthCompletion::LOGICAL_LABEL => {
                                        let bytes = next.recv::<GrowthCompletion>().await?.to_vec();
                                        actual_growth_data.set(Some(decode(&bytes)?));
                                    }
                                    GrownClosed::LOGICAL_LABEL => {
                                        let producer_status = next.recv::<GrownClosed>().await?;
                                        data.send::<GrownClosed>(&producer_status).await?;
                                        break producer_status;
                                    }
                                    label => return Err(ShellError::message(format!(
                                        "unexpected actual grown78 input {label}"))),
                                }
                            };
                        }
                        label => return Err(ShellError::message(format!(
                            "unexpected actual grown78 input {label}"))),
                    }
                    if public_request.is_some() && !public_contents.is_empty() {
                        let bytes = public_contents.pop_front().expect("actual received FIFO data");
                        data.send::<Grown>(&bytes.as_slice()).await?;
                        public_request.take();
                    }
                };
            }
            label => return Err(ShellError::message(format!(
                "unexpected actual grown78 input {label}"))),
        }
        if public_request.is_some() && !public_contents.is_empty() {
            let bytes = public_contents.pop_front().expect("actual received FIFO data");
            data.send::<Grown>(&bytes.as_slice()).await?;
            public_request.take();
        }
        if material_request.is_some() && !material_contents.is_empty() {
            let bytes = material_contents.pop_front().expect("actual received FIFO data");
            data.send::<GrowthMaterial>(&bytes.as_slice()).await?;
            material_request.take();
        }
    };
    Ok::<_, ShellError>(data)
};

// Direct alignment79 receiver134: prepared, not yet validated.
// Each genuine EOF enters the literal remaining receive loop; no runtime
// closure mask, completion counter or EOF Option authorizes termination.
async {
    use hibana_wasip1_runtime::choreofs::ChoreoFsRequest;
    use hibana_wasip1_runtime::protocol::FdReadReq;
    let mut data = alignment_data;
    let mut public_contents = std::collections::VecDeque::<Vec<u8>>::new();
    let mut public_request: Option<hibana_wasip1_runtime::protocol::FdReadReq> = None;
    loop {
        let next = data.offer_incoming().await?;
        match next.label() {
            AlignmentReading::LOGICAL_LABEL => {
                let bytes = next.recv::<AlignmentReading>().await?.to_vec();
                public_contents.push_back(bytes.clone());
            }
            AlignmentProducerClosed::LOGICAL_LABEL => {
                let _actual_producer_status = next.recv::<AlignmentProducerClosed>().await?;
                if public_request.take().is_some() {
                    if let Some(bytes) = public_contents.pop_front() {
                        data.send::<AlignmentReading>(&bytes.as_slice()).await?;
                    } else {
                        data.send::<AlignmentReading>(&&[][..]).await?;
                    }
                }
                break loop {
                    let next = data.offer_incoming().await?;
                    match next.label() {
                        ReadAlignmentResult::LOGICAL_LABEL => {
                            let actual_request = FdReadReq::request(&next.recv::<ReadAlignmentResult>().await?);
                            let _actual_request = actual_request;
                            if let Some(bytes) = public_contents.pop_front() {
                                data.send::<AlignmentReading>(&bytes.as_slice()).await?;
                            } else {
                                data.send::<AlignmentReading>(&&[][..]).await?;
                            }
                        }
                        AlignmentReaderClosed::LOGICAL_LABEL => {
                            let _actual_reader_status = next.recv::<AlignmentReaderClosed>().await?;
                            if public_request.is_some() {
                                return Err(ShellError::message("actual public reader closed before its accepted reply"));
                            }
                            public_contents.clear();
                            break;
                        }
                        label => return Err(ShellError::message(format!(
                            "unexpected actual alignment79 input {label}"))),
                    }
                };
            }
            ReadAlignmentResult::LOGICAL_LABEL => {
                let actual_request = FdReadReq::request(&next.recv::<ReadAlignmentResult>().await?);
                if public_request.replace(actual_request).is_some() {
                    return Err(ShellError::message("a second actual public read arrived before its reply"));
                }
            }
            AlignmentReaderClosed::LOGICAL_LABEL => {
                let _actual_reader_status = next.recv::<AlignmentReaderClosed>().await?;
                if public_request.is_some() {
                    return Err(ShellError::message("actual public reader closed before its accepted reply"));
                }
                public_contents.clear();
                break loop {
                    let next = data.offer_incoming().await?;
                    match next.label() {
                        AlignmentReading::LOGICAL_LABEL => {
                            let _actual_alignment = next.recv::<AlignmentReading>().await?;
                        }
                        AlignmentProducerClosed::LOGICAL_LABEL => {
                            let _actual_producer_status = next.recv::<AlignmentProducerClosed>().await?;
                            break;
                        }
                        label => return Err(ShellError::message(format!(
                            "unexpected actual alignment79 input {label}"))),
                    }
                };
            }
            label => return Err(ShellError::message(format!(
                "unexpected actual alignment79 input {label}"))),
        }
        if public_request.is_some() && !public_contents.is_empty() {
            let bytes = public_contents.pop_front().expect("actual received FIFO data");
            data.send::<AlignmentReading>(&bytes.as_slice()).await?;
            public_request.take();
        }
    };
    let actual_status = data.recv::<AlignmentResultClosed>().await?;
    data.send::<AlignmentResultClosed>(&actual_status).await?;
    Ok::<_, ShellError>(data)
};

// Inline real DATA82 material consumer for source19 plus policy21.
// Direct DATA82 localside141. Genuine EOF branches contain the remaining
// receives explicitly; no EOF Option, mask, or completion counter is retained.
// Original pending reads remain awaited. A completed Unavailable is consumed
// once before receiving the real withdrawal data and actual consumer EOF.
async {
    let startup = loop {
        let next = film_growth_data.offer_incoming().await?;
        match next.label() {
            AlignmentPassed::LOGICAL_LABEL => {
                break Ok(next.recv::<AlignmentPassed>().await?.to_vec());
            }
            FilmUnreleased::LOGICAL_LABEL => {
                break Err(next.recv::<FilmUnreleased>().await?);
            }
            Grown::LOGICAL_LABEL => {
                let bytes = next.recv::<Grown>().await?.to_vec();
                actual_withdrawal_data.set(Some(decode(&bytes)?));
            }
            label => return Err(ShellError::message(format!("unexpected material startup {label}"))),
        }
    };
    match startup {
        Ok(bytes) => film_growth_data.send::<AlignmentPassed>(&ReviewReply::from_bytes(&bytes)?).await?,
        Err(status) => {
            film_growth_data.send::<FilmUnreleased>(&status).await?;
            let status = film_growth_data.recv::<FilmGrowthClosed>().await?;
            film_growth_data.send::<FilmGrowthClosed>(&status).await?;
            return Ok::<_, ShellError>(film_growth_data);
        }
    }
    'material: loop {
        let original_result = film_growth_data.send::<MaterialRead>(&()).await;
        if let Err(error) = original_result {
            if !error.is_unavailable() {
                return Err(ShellError::from(error));
            }
            let status = loop {
                let incoming = film_growth_data.offer_incoming().await?;
                match incoming.label() {
                    Grown::LOGICAL_LABEL => {
                        let bytes = incoming.recv::<Grown>().await?.to_vec();
                        actual_withdrawal_data.set(Some(decode(&bytes)?));
                    }
                    FilmGrowthClosed::LOGICAL_LABEL => {
                        break incoming.recv::<FilmGrowthClosed>().await?;
                    }
                    label => return Err(ShellError::message(format!(
                        "unexpected real material withdrawal input {label}"))),
                }
            };
            film_growth_data.send::<FilmGrowthClosed>(&status).await?;
            break;
        }
        // The original MaterialRead has completed successfully.
        loop {
            let next = film_growth_data.offer_incoming().await?;
            match next.label() {
                GrowthMaterial::LOGICAL_LABEL => {
                    let bytes = next.recv::<GrowthMaterial>().await?.to_vec();
                    actual_material_data.set(Some(decode(&bytes)?));
                    continue 'material;
                }
                GrowthMaterialClosed::LOGICAL_LABEL => {
                    next.recv::<GrowthMaterialClosed>().await?;
                    // The producer's real empty response completes this read.
                    // Receive the consumer's own EOF before forwarding its bytes.
                    let status = loop {
                        let remaining = film_growth_data.offer_incoming().await?;
                        match remaining.label() {
                            FilmGrowthClosed::LOGICAL_LABEL => {
                                break remaining.recv::<FilmGrowthClosed>().await?;
                            }
                            Grown::LOGICAL_LABEL => {
                                let bytes = remaining.recv::<Grown>().await?.to_vec();
                                actual_withdrawal_data.set(Some(decode(&bytes)?));
                            }
                            label => return Err(ShellError::message(format!(
                                "unexpected material input after producer EOF {label}"))),
                        }
                    };
                    film_growth_data.send::<FilmGrowthClosed>(&status).await?;
                    break 'material;
                }
                FilmGrowthClosed::LOGICAL_LABEL => {
                    let consumer_status = next.recv::<FilmGrowthClosed>().await?;
                    // The read was already accepted. Drain its actual response
                    // while retaining the received consumer's status payload.
                    loop {
                        let remaining = film_growth_data.offer_incoming().await?;
                        match remaining.label() {
                            GrowthMaterial::LOGICAL_LABEL => {
                                let bytes = remaining.recv::<GrowthMaterial>().await?.to_vec();
                                actual_material_data.set(Some(decode(&bytes)?));
                                break;
                            }
                            GrowthMaterialClosed::LOGICAL_LABEL => {
                                remaining.recv::<GrowthMaterialClosed>().await?;
                                break;
                            }
                            Grown::LOGICAL_LABEL => {
                                let bytes = remaining.recv::<Grown>().await?.to_vec();
                                actual_withdrawal_data.set(Some(decode(&bytes)?));
                            }
                            label => return Err(ShellError::message(format!(
                                "unexpected material response after consumer EOF {label}"))),
                        }
                    }
                    film_growth_data.send::<FilmGrowthClosed>(&consumer_status).await?;
                    break 'material;
                }
                Grown::LOGICAL_LABEL => {
                    let bytes = next.recv::<Grown>().await?.to_vec();
                    actual_withdrawal_data.set(Some(decode(&bytes)?));
                }
                label => return Err(ShellError::message(format!("unexpected material reply {label}"))),
            }
        }
    }
    Ok::<_, ShellError>(film_growth_data)
};

// Direct film83 receiver134: prepared, not yet validated.
// Each genuine EOF enters the literal remaining receive loop; no runtime
// closure mask, completion counter or EOF Option authorizes termination.
async {
    use hibana_wasip1_runtime::choreofs::ChoreoFsRequest;
    use hibana_wasip1_runtime::protocol::FdReadReq;
    let mut data = film_result_data;
    let mut public_contents = std::collections::VecDeque::<Vec<u8>>::new();
    let mut public_request: Option<hibana_wasip1_runtime::protocol::FdReadReq> = None;
    loop {
        let next = data.offer_incoming().await?;
        match next.label() {
            MeasurementCompletion::LOGICAL_LABEL => {
                let bytes = next.recv::<MeasurementCompletion>().await?.to_vec();
                actual_film_measurement.set(bytes.clone());
                public_contents.push_back(bytes.clone());
            }
            FilmResultClosed::LOGICAL_LABEL => {
                let _actual_producer_status = next.recv::<FilmResultClosed>().await?;
                data.send::<FilmResultClosed>(&_actual_producer_status).await?;
                if public_request.take().is_some() {
                    if let Some(bytes) = public_contents.pop_front() {
                        data.send::<Reading<THICKNESS>>(&bytes.as_slice()).await?;
                    } else {
                        data.send::<Reading<THICKNESS>>(&&[][..]).await?;
                    }
                }
                break loop {
                    let next = data.offer_incoming().await?;
                    match next.label() {
                        ReadFilmReading::LOGICAL_LABEL => {
                            let actual_request = FdReadReq::request(&next.recv::<ReadFilmReading>().await?);
                            let _actual_request = actual_request;
                            if let Some(bytes) = public_contents.pop_front() {
                                data.send::<Reading<THICKNESS>>(&bytes.as_slice()).await?;
                            } else {
                                data.send::<Reading<THICKNESS>>(&&[][..]).await?;
                            }
                        }
                        FilmReaderClosed::LOGICAL_LABEL => {
                            let _actual_reader_status = next.recv::<FilmReaderClosed>().await?;
                            if public_request.is_some() {
                                return Err(ShellError::message("actual public reader closed before its accepted reply"));
                            }
                            public_contents.clear();
                            break;
                        }
                        label => return Err(ShellError::message(format!(
                            "unexpected actual film83 input {label}"))),
                    }
                };
            }
            ReadFilmReading::LOGICAL_LABEL => {
                let actual_request = FdReadReq::request(&next.recv::<ReadFilmReading>().await?);
                if public_request.replace(actual_request).is_some() {
                    return Err(ShellError::message("a second actual public read arrived before its reply"));
                }
            }
            FilmReaderClosed::LOGICAL_LABEL => {
                let _actual_reader_status = next.recv::<FilmReaderClosed>().await?;
                if public_request.is_some() {
                    return Err(ShellError::message("actual public reader closed before its accepted reply"));
                }
                public_contents.clear();
                break loop {
                    let next = data.offer_incoming().await?;
                    match next.label() {
                        MeasurementCompletion::LOGICAL_LABEL => {
                            let bytes = next.recv::<MeasurementCompletion>().await?.to_vec();
                            actual_film_measurement.set(bytes.clone());
                        }
                        FilmResultClosed::LOGICAL_LABEL => {
                            let _actual_producer_status = next.recv::<FilmResultClosed>().await?;
                            data.send::<FilmResultClosed>(&_actual_producer_status).await?;
                            break;
                        }
                        label => return Err(ShellError::message(format!(
                            "unexpected actual film83 input {label}"))),
                    }
                };
            }
            label => return Err(ShellError::message(format!(
                "unexpected actual film83 input {label}"))),
        }
        if public_request.is_some() && !public_contents.is_empty() {
            let bytes = public_contents.pop_front().expect("actual received FIFO data");
            data.send::<Reading<THICKNESS>>(&bytes.as_slice()).await?;
            public_request.take();
        }
    };
    Ok::<_, ShellError>(data)
};

};
    async {
        let (head_values, (thickness_inbox, mut stepper, power, mut owned_stage,
            exposure_status, exposure_reply, exposure_arguments,
            exposure_publication_payload, exposure_completed, actual_dose,
            actual_profile)) = async {
            async {
    let values = async {
        async {
            let values = async {
// Inline all_work metadata children. Actual bootstrap39/44 already transferred
// each real guest file, so these bodies serve metadata only; they do not call
// file_metadata::run (which would perform the initial transfer again).
// Each original owner returns the same Endpoint for the actual handback tail.
async {
    async {
        localside::file_metadata::serve(&mut photo_metadata.borrow(&mut ()),
            [files[0], files[6], files[7]]).await?;
        // Receive the actual65 from its data producer while all_work is active.
        let mut returned_photo_finish = photo_metadata.recv::<Loan<PHOTO_FINISH_FILE>>().await?;
        let pattern_closed_status = returned_photo_finish.recv::<PatternResultClosed>().await?;
        Ok::<_, ShellError>((photo_metadata, returned_photo_finish, pattern_closed_status))
    };
    async {
        use choreofix::shell::imp::file_data::FileData;
        let actual_file_exit = {
            let mut storage = ();
            let mut view = cvd_metadata.borrow(&mut storage);
            let mut objects = [deposition_files[0], deposition_files[1], deposition_files[2],
                deposition_files[3], deposition_files[4], deposition_files[5]].map(FileData::new);
            loop {
                let label = view.offer().await?.label();
                if label == FileExit::LOGICAL_LABEL {
                    let status = view.recv::<FileExit>().await?;
                    if status != 0 {
                        return Err(ShellError::message(format!("shell exited with {status}")));
                    }
                    break status;
                }
                localside::file_metadata::reply(&mut view, label, &mut objects).await?;
            }
        };
        let mut returned_dep_inbox = cvd_metadata.recv::<Loan<DEP_INBOX>>().await?;
        if returned_dep_inbox.recv::<GrownClosed>().await? != actual_file_exit {
            return Err(ShellError::message("Grown EOF differs from actual DEP FileExit"));
        }
        if returned_dep_inbox.recv::<AlignmentResultClosed>().await? != actual_file_exit {
            return Err(ShellError::message("Alignment EOF differs from actual DEP FileExit"));
        }
        Ok::<_, ShellError>((cvd_metadata, returned_dep_inbox))
    };
    async {
        localside::file_metadata::serve(&mut etch_metadata.borrow(&mut ()),
            [etcher_files[0], etcher_files[3], etcher_files[4], etcher_files[5]]).await?;
        Ok::<_, ShellError>(etch_metadata)
    };
    async {
        localside::file_metadata::serve(&mut calibration_data.borrow(&mut ()),
            [etcher_files[1], etcher_files[2]]).await?;
        Ok::<_, ShellError>(calibration_data)
    };
    async {
        localside::file_metadata::serve(&mut measure_metadata.borrow(&mut ()),
            [measure_files[0], measure_files[1], measure_files[2]]).await?;
        Ok::<_, ShellError>(measure_metadata)
    };
    async {
        localside::file_metadata::serve(&mut etch_measure_metadata.borrow(&mut ()),
            profile_files).await?;
        Ok::<_, ShellError>(etch_measure_metadata)
    };
    async {
        localside::file_metadata::serve(&mut control_metadata.borrow(&mut ()),
            report_files).await?;
        Ok::<_, ShellError>(control_metadata)
    };
    async {
        localside::file_metadata::serve(&mut integration_metadata.borrow(&mut ()),
            [integration_files[0], integration_files[3], integration_files[4],
             integration_files[5]]).await?;
        Ok::<_, ShellError>(integration_metadata)
    };
    async {
        localside::file_metadata::serve(&mut reference_metadata.borrow(&mut ()),
            [integration_files[1], integration_files[2]]).await?;
        Ok::<_, ShellError>(reference_metadata)
    };
    async {
        localside::file_metadata::serve(&mut final_cd_metadata.borrow(&mut ()),
            [files[8]]).await?;
        Ok::<_, ShellError>(final_cd_metadata)
    };
    async {
        localside::file_metadata::serve(&mut thickness_metadata.borrow(&mut ()),
            [deposition_files[6], deposition_files[7]]).await?;
        Ok::<_, ShellError>(thickness_metadata)
    };
    async {
        localside::file_metadata::serve(&mut pattern_metadata.borrow(&mut ()),
            [files[4]]).await?;
        Ok::<_, ShellError>(pattern_metadata)
    };
    async {
        let mut metadata = rv.enter(session, &dose_object_metadata_p)?;
        localside::file_metadata::serve(&mut metadata.borrow(&mut ()), [files[1]]).await
    };
    async {
        let mut metadata = rv.enter(session, &profile_object_metadata_p)?;
        localside::file_metadata::serve(&mut metadata.borrow(&mut ()), [files[2]]).await
    };
    async {
        let mut metadata = rv.enter(session, &pattern_ready_metadata_p)?;
        localside::file_metadata::serve(&mut metadata.borrow(&mut ()), [files[5]]).await
    };
    async {
        let mut metadata = rv.enter(session, &film_measure_metadata_p)?;
        localside::file_metadata::serve(&mut metadata.borrow(&mut ()),
            [measure_files[3], measure_files[4], measure_files[5]]).await
    };
};
// Actual private shell I/O children; each finishes on its guest's real Exit.
async {
    async {
        let mut term = rv.enter(session, &term_p)?;
        localside::private_io::run(&mut term, PrivateFs::new(shell, bus, &files)).await
    };
    async {
        let mut term = rv.enter(session, &dep_term_p)?;
        localside::private_io::run(&mut term,
            PrivateFs::new(dep_shell, bus, &deposition_files)).await
    };
    async {
        let mut term = rv.enter(session, &etch_term_p)?;
        localside::private_io::run(&mut term,
            PrivateFs::new(etch_shell, bus, &etcher_files)).await
    };
    async {
        let mut term = rv.enter(session, &measure_term_p)?;
        let objects = [measure_files.as_slice(), profile_files.as_slice()].concat();
        localside::private_io::run(&mut term,
            PrivateFs::new(measure_shell, bus, &objects)).await
    };
    async {
        let mut term = rv.enter(session, &control_term_p)?;
        localside::private_io::run(&mut term,
            PrivateFs::new(control_shell, bus, &report_files)).await
    };
    async {
        let mut term = rv.enter(session, &integration_term_p)?;
        localside::private_io::run(&mut term,
            PrivateFs::new(integration_shell, bus, &integration_files)).await
    };
    Ok::<(), ShellError>(())
};


// Guest and DATA43 progress from their original inputs. Plasma owns one final
// runtime slot across the real guest return, and65's handback stays independent
// of the other guest files' retirement. No already-polled future escapes.
async move {
    let mut plasma_work = // Direct pattern receiver131 phase02. Candidate; component validation required.
// Genuine incoming EOF chooses the remaining literal receive loop. The two
// statuses are actual payloads; no presence flag authorizes completion.
async move {
    use hibana_wasip1_runtime::choreofs::ChoreoFsRequest;
    let mut data = plasma;
    let mut unread = std::collections::VecDeque::<Vec<u8>>::new();
    let mut requested: Option<hibana_wasip1_runtime::protocol::FdReadReq> = None;
    let (producer_status, reader_status) = loop {
        let next = data.offer_incoming().await?;
        match next.label() {
            PatternLoaded::LOGICAL_LABEL => {
                unread.push_back(next.recv::<PatternLoaded>().await?.to_vec());
            }
            PatternFailed::LOGICAL_LABEL => {
                unread.push_back(next.recv::<PatternFailed>().await?.to_vec());
            }
            PatternEtch::LOGICAL_LABEL => { next.recv::<PatternEtch>().await?; }
            ReadPattern::LOGICAL_LABEL => {
                let actual = hibana_wasip1_runtime::protocol::FdReadReq::request(
                    &next.recv::<ReadPattern>().await?);
                if actual.0.fd() != 7 || actual.0.max_len() == 0 {
                    return Err(ShellError::message("pattern requires its actual nonzero fd7 read"));
                }
                if requested.replace(actual).is_some() {
                    return Err(ShellError::message("a second actual fd_read arrived before its reply"));
                }
            }
            PatternInputClosed::LOGICAL_LABEL => {
                let producer_status = next.recv::<PatternInputClosed>().await?;
                // A previously accepted real read receives data or empty EOF.
                if requested.take().is_some() {
                    let bytes = unread.pop_front().unwrap_or_default();
                    data.send::<PatternResult>(&bytes.as_slice()).await?;
                }
                let reader_status = loop {
                    let next = data.offer_incoming().await?;
                    match next.label() {
                        ReadPattern::LOGICAL_LABEL => {
                            let actual = hibana_wasip1_runtime::protocol::FdReadReq::request(
                                &next.recv::<ReadPattern>().await?);
                            if actual.0.fd() != 7 || actual.0.max_len() == 0 {
                                return Err(ShellError::message("pattern requires its actual nonzero fd7 read"));
                            }
                            let bytes = unread.pop_front().unwrap_or_default();
                            data.send::<PatternResult>(&bytes.as_slice()).await?;
                        }
                        PublishedReaderClosed::LOGICAL_LABEL => {
                            break next.recv::<PublishedReaderClosed>().await?;
                        }
                        label => return Err(ShellError::message(format!(
                            "unexpected pattern input after actual producer EOF: {label}"))),
                    }
                };
                break (producer_status, reader_status);
            }
            PublishedReaderClosed::LOGICAL_LABEL => {
                let reader_status = next.recv::<PublishedReaderClosed>().await?;
                if requested.is_some() {
                    return Err(ShellError::message("actual reader closed before its accepted read reply"));
                }
                unread.clear();
                let producer_status = loop {
                    let next = data.offer_incoming().await?;
                    match next.label() {
                        PatternLoaded::LOGICAL_LABEL => { next.recv::<PatternLoaded>().await?; }
                        PatternFailed::LOGICAL_LABEL => { next.recv::<PatternFailed>().await?; }
                        PatternEtch::LOGICAL_LABEL => { next.recv::<PatternEtch>().await?; }
                        PatternInputClosed::LOGICAL_LABEL => {
                            break next.recv::<PatternInputClosed>().await?;
                        }
                        label => return Err(ShellError::message(format!(
                            "unexpected pattern input after actual reader EOF: {label}"))),
                    }
                };
                break (producer_status, reader_status);
            }
            label => return Err(ShellError::message(format!("unexpected pattern data input {label}"))),
        }
        if requested.is_some() && !unread.is_empty() {
            let bytes = unread.pop_front().expect("actual buffered result");
            data.send::<PatternResult>(&bytes.as_slice()).await?;
            requested.take();
        }
    };
    if producer_status != reader_status {
        return Err(ShellError::message("producer and reader carry different actual guest Exit statuses"));
    }
    // Both genuine receives completed structurally. The enclosing direct
    // producer localside joins the completed guest's actual65, returns it via
    // this actual43, then sends the existing public241 to its real new owner.
    Ok::<_, ShellError>((data, producer_status))
}
;
    let (mut finishing, mut inbox, mut dose, mut profile, mut pattern,
        mut ready, mut check, status, mut vm) = hibana_runtime::race(
        // Direct LITHO guest and actual file lifetimes; uncompiled integration draft.
// Every returned value is the Endpoint from this guest's actual mounts.
        async move {
            let [
                mut load,
                mut loaded,
                mut dose,
                mut dosed,
                mut profile,
                mut profiled,
                mut pattern,
                mut patterned,
                mut inspection,
                mut inspected,
                mut ready,
                mut validation_request,
                mut validation,
                mut disposition_request,
                mut disposition,
                mut final_cd,
                mut final_cd_result,
            ] = [(); 17].map(|_| owner_guest_buffer());
            let file = ChoreoFsFile::new(exposure_file, litho_inbox)
                .write_as::<Expose>(&mut load)
                .read_as::<(ReadExposed, Exposed)>(&mut loaded)
                .file(validation_file)?
                .write_as::<ReadFabricationValidation<CONFIRM_LITHO>>(&mut validation_request)
                .read_as::<FabricationValidation<CONFIRM_LITHO>>(&mut validation)
                .file(disposition_file)?
                .write_as::<ReadDisposition<LITHO_DISPOSITION>>(&mut disposition_request)
                .read_as::<LotDisposition<LITHO_DISPOSITION>>(&mut disposition);
            let dose = ChoreoFsFile::new(dose_file, dose_endpoint)
                .write_as::<MonitorRequest<EXPOSURE_DOSE>>(&mut dose)
                .read_as::<(ReadDose, MonitorReading<EXPOSURE_DOSE>)>(&mut dosed);
            let profile = ChoreoFsFile::new(profile_file, profile_endpoint)
                .write_as::<Profile>(&mut profile)
                .read_as::<(ReadProfile, ProfileReading)>(&mut profiled);
            let pattern = ChoreoFsFile::new(pattern_file, photo_finish)
                .write_as::<PatternEtch>(&mut pattern)
                .read_as::<(ReadPattern, PatternResult)>(&mut patterned);
            let ready = ChoreoFsFile::new(ready_file, pattern_ready_endpoint)
                .write_as::<ReleasePattern>(&mut ready);
            let finishing = ChoreoFsFile::new(final_cd_file, final_cd_inbox)
                .write_as::<Dimension<FINAL_CD>>(&mut final_cd)
                .read_as::<Reading<FINAL_CD>>(&mut final_cd_result);
            let inspection = ChoreoFsFile::new(inspection_file, pattern_check)
                .write_as::<MonitorRequest<ETCH_ENDPOINT>>(&mut inspection)
                .read_as::<MonitorReading<ETCH_ENDPOINT>>(&mut inspected);
            let mounts = ChoreoFsFiles::new(vm)
                .file(inspection)?
                .file(file)?
                .file(dose)?
                .file(profile)?
                .file(pattern)?
                .file(ready)?
                .file(finishing)?;
            let mut memory = owner_guest_buffer();
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(module, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run().await?;
            let status = exit.status() as i32;
            let (
                vm,
                (finishing, (ready, (pattern, (profile, (dose, (file, (inspection, ()))))))),
            ) = mounts.into_parts();
            let inbox = file.into_endpoint();
            let dose = dose.into_endpoint();
            let profile = profile.into_endpoint();
            let check = inspection.into_endpoint();
            let pattern = pattern.into_endpoint();
            let ready = ready.into_endpoint();
            let finishing = finishing.into_endpoint();

            Ok::<_, ShellError>((finishing, inbox, dose, profile, pattern, ready, check, status, vm))
        },
        async {
            let _actual = (&mut plasma_work).await?;
            Err(ShellError::message("DATA43 completed before its original guest reader sent EOF"))
        },
    ).await?;
    let ((finishing, inbox, dose, profile, ready, check), plasma) = async {
        async {
            let (inbox, dose, profile, ready, check, (), finishing) = async {
                async {
                    inbox.send::<FileExit>(&status).await?;
                    inbox.send::<ValidationReadClosed<LITHO_VALIDATION_EXIT>>(&status).await?;
                    inbox.send::<PublishedReaderClosed>(&status).await?;
                    inbox.send::<Exit>(&status).await?;
                    Ok::<_, ShellError>(inbox)
                };
                async {
                    dose.send::<FileExit>(&status).await?;
                    dose.send::<PublishedReaderClosed>(&status).await?;
                    Ok::<_, ShellError>(dose)
                };
                async {
                    profile.send::<FileExit>(&status).await?;
                    profile.send::<PublishedReaderClosed>(&status).await?;
                    Ok::<_, ShellError>(profile)
                };
                async {
                    ready.send::<FileExit>(&status).await?;
                    ready.send::<PatternReadyClosed>(&status).await?;
                    Ok::<_, ShellError>(ready)
                };
                async {
                    check.send::<FileExit>(&status).await?;
                    Ok::<_, ShellError>(check)
                };
                async {
                    vm.send::<Exit>(&status).await?;
                    Ok::<(), ShellError>(())
                };
                async {
                    finishing.send::<FileExit>(&status).await?;
                    finishing.send::<CdClosed>(&status).await?;
                    if finishing.recv::<CdClosed>().await? != status {
                        return Err(ShellError::message("CD EOF differs from actual LITHO Exit"));
                    }
                    Ok::<_, ShellError>(finishing)
                };
            }.await?;
            Ok::<_, ShellError>((finishing, inbox, dose, profile, ready, check))
        };
        async {
            let ((), (mut plasma, pattern_status)) = async {
                async {
                    pattern.send::<FileExit>(&status).await?;
                    pattern.send::<PublishedReaderClosed>(&status).await?;
                    pattern.send::<PatternInputClosed>(&status).await?;
                    Ok::<(), ShellError>(())
                };
                async { (&mut plasma_work).await };
            }.await?;
            if pattern_status != status {
                return Err(ShellError::message("Pattern inputs differ from actual LITHO Exit"));
            }
            plasma.send::<Loan<PHOTO_FINISH_FILE>>(pattern).await?;
            plasma.send::<PatternResultClosed>(&pattern_status).await?;
            Ok::<_, ShellError>(plasma)
        };
    }.await?;
    ::core::mem::drop(plasma_work);
    Ok::<_, ShellError>((finishing, inbox, dose, profile, ready, check, status, plasma))
};

// Direct DEP guest. Public G/A reads carry their real fd_read request.
// Direct ETCH guest; both real borrowed request files survive actual exit.
        async move {
            let [
                mut load,
                mut loaded,
                mut rate,
                mut reading,
                mut stress,
                mut stressed,
                mut ready,
                mut validation_request,
                mut validation,
                mut disposition_request,
                mut disposition,
            ] = [(); 11].map(|_| vec![0; GUEST_MEMORY_BYTES]);
            let file = ChoreoFsFile::new(etch_load, etch_inbox)
                .write_as::<ReactiveEtch>(&mut load)
                .read_as::<EtchResult>(&mut loaded)
                .file(etch_ready)?
                .write_as::<ReleaseEtch>(&mut ready)
                .file(etch_validation)?
                .write_as::<ReadFabricationValidation<CONFIRM_ETCH>>(&mut validation_request)
                .read_as::<FabricationValidation<CONFIRM_ETCH>>(&mut validation)
                .file(etch_disposition)?
                .write_as::<ReadDisposition<ETCH_DISPOSITION>>(&mut disposition_request)
                .read_as::<LotDisposition<ETCH_DISPOSITION>>(&mut disposition);
            let calibration = ChoreoFsFile::new(etch_rate, calibration_file)
                .write_as::<MonitorRequest<ETCH_RATE>>(&mut rate)
                .read_as::<MonitorReading<ETCH_RATE>>(&mut reading)
                .file(stress_reading)?
                .write_as::<Stress>(&mut stress)
                .read_as::<StressReading>(&mut stressed);
            let mounts = ChoreoFsFiles::new(etch_guest).file(file)?.file(calibration)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(module, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run().await?;
            let status = exit.status() as i32;
            let (mut vm, (calibration, (file, ()))) = mounts.into_parts();
            let mut calibration = calibration.into_endpoint();
            calibration.send::<FileExit>(&status).await?;
            let mut inbox = file.into_endpoint();
            inbox
                .send::<ValidationReadClosed<ETCH_VALIDATION_EXIT>>(&status)
                .await?;
            inbox.send::<EtcherClosed>(&status).await?;
            calibration.recv::<EtcherClosed>().await?;
            inbox.send::<FileExit>(&status).await?;
            vm.send::<Exit>(&status).await?;
            Ok::<_, ShellError>((inbox, calibration, status))
        };
// Direct MEASURER guest. Requires closure-pattern-source06's real245forward
// after emptyReady; incoming-only postlude cannot select obsolete outgoing CD.
// All mounted values return from this actual run, including the real root28.
        async move {
            let [
                mut ready,
                mut cd,
                mut measured,
                mut report,
                mut film,
                mut thickness,
                mut measured_film,
                mut report_film,
            ] = [(); 8].map(|_| vec![0; GUEST_MEMORY_BYTES]);
            let file = ChoreoFsFile::new(measure_files[0], measure_inbox)
                .read_as::<hibana_wasip1_runtime::ChoreoFsReadEither<
                    FabReady<LITHO_INBOX>, PatternReadyEof,
                >>(&mut ready)
                .file(measure_files[1])?
                .write_as::<Dimension<CD>>(&mut cd)
                .read_as::<Reading<CD>>(&mut measured)
                .file(measure_files[2])?
                .write_as::<RequestReport>(&mut report);
            let film_file = ChoreoFsFile::new(measure_files[3], film_readout)
                .read_as::<FilmNotice>(&mut film)
                .file(measure_files[4])?
                .write_as::<Dimension<THICKNESS>>(&mut thickness)
                .read_as::<(ReadFilmReading, Reading<THICKNESS>)>(&mut measured_film)
                .file(measure_files[5])?
                .write_as::<RequestFilmReport>(&mut report_film);
            let [mut etch_ready, mut profile, mut reading, mut etch_report] =
                [(); 4].map(|_| vec![0; GUEST_MEMORY_BYTES]);
            let profile_file = ChoreoFsFile::new(profile_files[0], etch_measure_endpoint)
                .read_as::<EtchNotice>(&mut etch_ready)
                .file(profile_files[1])?
                .write_as::<Dimension<PROFILE>>(&mut profile)
                .read_as::<Reading<PROFILE>>(&mut reading)
                .file(profile_files[2])?
                .write_as::<RequestProfileReport>(&mut etch_report);
            let mounts = ChoreoFsFiles::new(measurer)
                .file(file)?
                .file(film_file)?
                .file(profile_file)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(module, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run().await?;
            let status = exit.status() as i32;
            let (mut vm, (profile_file, (film_file, (file, ())))) = mounts.into_parts();
            let mut inbox = file.into_endpoint();
            let mut film_file = film_file.into_endpoint();
            let mut etch = profile_file.into_endpoint();
            async {
                async {
                    inbox.send::<FileExit>(&status).await?;
                    loop {
                        let next = inbox.offer_incoming().await?;
                        match next.label() {
                            label if label == FabReady::<LITHO_INBOX>::LOGICAL_LABEL => {
                                next.recv::<FabReady<LITHO_INBOX>>().await?;
                            }
                            PatternReadyEof::LOGICAL_LABEL => {
                                next.recv::<PatternReadyEof>().await?;
                            }
                            PatternReadyClosed::LOGICAL_LABEL => {
                                // The actual LITHO status is distinct from
                                // this MEASURER's actual Exit below.
                                next.recv::<PatternReadyClosed>().await?;
                                break;
                            }
                            label => return Err(ShellError::message(format!("unexpected Pattern reader EOF {label}"))),
                        }
                    }
                    inbox.send::<PatternMeasurementsClosed>(&status).await?;
                    Ok::<(), ShellError>(())
                };
                async {
                    etch.send::<FileExit>(&status).await?;
                    if let Err(error) = etch.recv::<EtchNotice>().await
                        && !error.is_unavailable()
                    {
                        return Err(error.into());
                    }
                    etch.recv::<EtchNoticeClosed>().await?;
                    etch.send::<EtchMeasurementsClosed>(&status).await?;
                    Ok::<(), ShellError>(())
                };
                async {
                    film_file.send::<FileExit>(&status).await?;
                    film_file.send::<FilmReaderClosed>(&status).await?;
                    if let Err(error) = film_file.recv::<FilmNotice>().await
                        && !error.is_unavailable()
                    {
                        return Err(error.into());
                    }
                    film_file.send::<FilmDone>(&status).await?;
                    film_file.send::<FilmGrowthClosed>(&status).await?;
                    film_file.recv::<FilmClosed>().await?;
                    Ok::<(), ShellError>(())
                };
                async {
                    vm.send::<Exit>(&status).await?;
                    Ok::<(), ShellError>(())
                };
                Ok::<(), ShellError>(())
            }.await?;
            Ok::<_, ShellError>((vm, inbox, film_file, etch, status))
        };
// Direct CONTROL guest, returning its actual23 after all real input EOFs.
        async move {
            let [
                mut pattern,
                mut request,
                mut film,
                mut etch_request,
                mut etch,
                mut validation,
                mut validation_result,
                mut publication,
                mut publication_result,
            ] = [(); 9].map(|_| vec![0; GUEST_MEMORY_BYTES]);
            let file = ChoreoFsFile::new(report_files[0], control_inbox)
                .read_as::<PatternReport>(&mut pattern)
                .file(report_files[1])?
                .write_as::<ReadFilmReport>(&mut request)
                .read_as::<FilmReport>(&mut film)
                .file(report_files[2])?
                .write_as::<ReadEtchReport>(&mut etch_request)
                .read_as::<EtchProfileReport>(&mut etch)
                .file(report_files[3])?
                .write_as::<CrossReference>(&mut validation)
                .read_as::<CrossReferenceResult>(&mut validation_result)
                .file(report_files[4])?
                .write_as::<Confirmation<ALL_VALIDATED>>(&mut publication)
                .read_as::<PublicationResult>(&mut publication_result);
            let mounts = ChoreoFsFiles::new(controller).file(file)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(module, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run().await?;
            let status = exit.status() as i32;
            let (mut controller, (file, ())) = mounts.into_parts();
            let mut inbox = file.into_endpoint();
            inbox.send::<Exit>(&status).await?;
            inbox.send::<CrossReferenceExit>(&status).await?;
            inbox.send::<ValidationExit>(&status).await?;
            inbox.send::<FileExit>(&status).await?;
            controller.send::<Exit>(&status).await?;
            Ok::<_, ShellError>((inbox, status))
        };
// Direct integration guest; actual2 and56 are both returned to the outer scope.
        async move {
            let [
                mut inquiry,
                mut validated,
                mut mount,
                mut mounted,
                mut measure,
                mut measured,
                mut film,
                mut film_result,
                mut uniformity,
                mut uniformity_result,
                mut disposition,
                mut publication,
            ] = [(); 12].map(|_| vec![0; GUEST_MEMORY_BYTES]);
            let file = ChoreoFsFile::new(integration_files[0], wafer_inbox)
                .write_as::<ReadValidation>(&mut inquiry)
                .read_as::<Validated>(&mut validated)
                .file(integration_files[3])?
                .write_as::<FilmIntegrity>(&mut film)
                .read_as::<FilmResult>(&mut film_result)
                .file(integration_files[4])?
                .write_as::<Uniformity>(&mut uniformity)
                .read_as::<UniformityResult>(&mut uniformity_result)
                .file(integration_files[5])?
                .write_as::<PublishDisposition>(&mut disposition)
                .read_as::<DispositionPublished>(&mut publication);
            let finishing = ChoreoFsFile::new(integration_files[1], reference_inbox)
                .write_as::<Mount>(&mut mount)
                .read_as::<Mounted>(&mut mounted)
                .file(integration_files[2])?
                .write_as::<Measure>(&mut measure)
                .read_as::<Measured>(&mut measured);
            let mounts = ChoreoFsFiles::new(engineer).file(file)?.file(finishing)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(module, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run().await?;
            let status = exit.status() as i32;
            let (mut engineer, (finishing, (file, ()))) = mounts.into_parts();
            let mut inbox = file.into_endpoint();
            inbox.send::<ReferenceChecksClosed>(&status).await?;
            inbox.send::<ReferenceChecksClosed>(&status).await?;
            inbox.send::<ReferenceChecksClosed>(&status).await?;
            inbox.send::<IntegrationExit>(&status).await?;
            inbox.send::<FileExit>(&status).await?;
            engineer.send::<Exit>(&status).await?;
            let mut finishing = finishing.into_endpoint();
            finishing.send::<FileExit>(&status).await?;
            finishing.send::<OverlayClosed>(&status).await?;
            finishing.recv::<ReferenceClosed>().await?;
            Ok::<_, ShellError>((finishing, inbox, status))
        };
            async {
                let returned_pattern_wafer = operator.recv::<MountedWafer<PATTERN_WAFER>>().await?;
                Ok::<_, ShellError>((operator, returned_pattern_wafer))
            };
// Isolated owned45 monitor body; requires the matching source45 custody and
// the unimplemented shared67/P/POWER work scope listed in README.md.
// Actual21 lives at37, receives owned45 after the actual65->44 P request,
// and returns that same45 after the complete real86 or46 return chain.
// DATA66 writes actor67's material Cell from its actual99/86 receives.
async {
    let mut monitor = pattern_monitor;
    loop {
        let incoming = monitor.offer_incoming().await?;
        match incoming.label() {
            PatternMaterialClosed::LOGICAL_LABEL => {
                let status = incoming.recv::<PatternMaterialClosed>().await?;
                monitor.send::<PatternMaterialClosed>(&status).await?;
                break;
            }
            label if label == Loan::<ETCH_POWER>::LOGICAL_LABEL => {
                let mut power = incoming.recv::<Loan<ETCH_POWER>>().await?;
                let request = power.recv::<PatternEtch>().await?;
                let args = InstrumentRequest::<PATTERN_ETCH>::try_from(request.as_bytes())?;
                power.send::<ChamberPermit<PATTERN_ETCH>>(&args).await?;
                let outcome = power.offer_incoming().await?;
                match outcome.label() {
                    PatternFailed::LOGICAL_LABEL => {
                        let bytes = outcome.recv::<PatternFailed>().await?.to_vec();
                        power.send::<PatternFailed>(&ReviewReply::from_bytes(&bytes)?).await?;
                        let bytes = monitor.recv::<PatternFailed>().await?.to_vec();
                        monitor.send::<PatternFailed>(&ReviewReply::from_bytes(&bytes)?).await?;
                    }
                    label if label == MountedWafer::<PATTERN_WAFER>::LOGICAL_LABEL => {
                        let actual = outcome.recv::<MountedWafer<PATTERN_WAFER>>().await?;
                        power.send::<MountedWafer<PATTERN_WAFER>>(actual).await?;
                        let mut chamber = monitor.recv::<MountedWafer<PATTERN_WAFER>>().await?;
                        loop {
                            let arguments = InstrumentRequest::<ETCH_ENDPOINT>::try_from(
                                chamber.recv::<MonitorRequest<ETCH_ENDPOINT>>().await?.as_bytes())?;
                            chamber.send::<MonitorRequest<ETCH_ENDPOINT>>(&arguments).await?;
                            let bytes = chamber.recv::<MonitorReading<ETCH_ENDPOINT>>().await?.to_vec();
                            match decode(&bytes)?["success"].as_bool() {
                                Some(true) => {
                                    chamber.send::<EndpointPassed>(
                                        &ReviewReply::from_bytes(&bytes)?).await?;
                                    monitor.send::<ClearedPattern>(
                                        &ReviewReply::from_bytes(&bytes)?).await?;
                                    monitor.send::<MountedWafer<PATTERN_WAFER>>(chamber).await?;
                                    break;
                                }
                                Some(false) => {
                                    chamber.send::<EndpointFailed>(
                                        &ReviewReply::from_bytes(&bytes)?).await?;
                                }
                                None => return Err(ShellError::message(
                                    "actual Endpoint reading has no success outcome")),
                            }
                        }
                        let actual = power.recv::<MountedWafer<PATTERN_WAFER>>().await?;
                        power.send::<MountedWafer<PATTERN_WAFER>>(actual).await?;
                    }
                    label => return Err(ShellError::message(format!(
                        "unexpected Pattern outcome on actual45: {label}"))),
                }
                // Actor67's45 receive follows its actual44-received46 in the
                // source. A queued45 loan cannot enable earlier reuse at67.
                monitor.send::<Loan<ETCH_POWER>>(power).await?;
            }
            label => return Err(ShellError::message(format!(
                "unexpected Pattern monitor input with actual45 custody: {label}"))),
        }
    }
    Ok::<_, ShellError>(monitor)
};
// Direct actual publication forwarding. Every published/refused response is
// forwarded with its exact bytes, including later revisions. No accepted flag.
async {
    let mut publisher = rv.enter(session, &publisher_p)?;
    loop {
        let next = publisher.offer_incoming().await?;
        match next.label() {
            ValidationPublished::LOGICAL_LABEL => {
                let bytes = next.recv::<ValidationPublished>().await?.to_vec();
                publisher.send::<ValidationPublished>(&ReviewReply::from_bytes(&bytes)?).await?;
            }
            ValidationRefused::LOGICAL_LABEL => {
                let bytes = next.recv::<ValidationRefused>().await?.to_vec();
                publisher.send::<ValidationRefused>(&ReviewReply::from_bytes(&bytes)?).await?;
            }
            ValidationPublicationsClosed::LOGICAL_LABEL => {
                let status = next.recv::<ValidationPublicationsClosed>().await?;
                publisher.send::<ValidationPublicationsClosed>(&status).await?;
                break;
            }
            label => return Err(ShellError::message(format!("unexpected publication input {label}"))),
        }
    }
    Ok::<(), ShellError>(())
};
// Direct PHOTO66 candidate136. The actual first EOF selects each remaining
// literal receive loop. No runtime EOF mask/counter/Option controls termination.
// Metadata operations are visible here; FileData remains a data-only owner.
async move {
    use choreofix::shell::imp::file_data::FileData;
    use hibana_wasip1_runtime::{
        choreofs::{ChoreoFsObject, ChoreoFsObjectSet, ChoreoFsRequest}, protocol,
    };
    let mut data = photo_finish_data;
    let mut objects = [FileData::new(files[3])];
    let mut material: Option<Vec<u8>> = None;
    let (metadata_status, material_status, ready_status) = loop {
    let next = data.offer_incoming().await?;
    match next.label() {
        ClearedPattern::LOGICAL_LABEL => {
            let bytes = next.recv::<ClearedPattern>().await?.to_vec();
            actual_pattern_material.set(Some(decode(&bytes)?));
            material = Some(bytes);
        }
        PatternFailed::LOGICAL_LABEL => {
            let bytes = next.recv::<PatternFailed>().await?.to_vec();
            actual_pattern_material.set(Some(decode(&bytes)?));
            material = Some(bytes);
        }
        ReleasePattern::LOGICAL_LABEL => {
            next.recv::<ReleasePattern>().await?;
            let actual = material.as_ref().ok_or_else(||
                ShellError::message("source admitted Pattern release before actual material"))?;
            if decode(actual)?["success"] != true {
                return Err(ShellError::message("source admitted Pattern release after actual failed material"));
            }
            data.send::<FabReady<LITHO_INBOX>>(&actual.as_slice()).await?;
        }
        FileExit::LOGICAL_LABEL => {
            let metadata_status = next.recv::<FileExit>().await?;
            break loop {
    let next = data.offer_incoming().await?;
    match next.label() {
        ClearedPattern::LOGICAL_LABEL => {
            let bytes = next.recv::<ClearedPattern>().await?.to_vec();
            actual_pattern_material.set(Some(decode(&bytes)?));
            material = Some(bytes);
        }
        PatternFailed::LOGICAL_LABEL => {
            let bytes = next.recv::<PatternFailed>().await?.to_vec();
            actual_pattern_material.set(Some(decode(&bytes)?));
            material = Some(bytes);
        }
        ReleasePattern::LOGICAL_LABEL => {
            next.recv::<ReleasePattern>().await?;
            let actual = material.as_ref().ok_or_else(||
                ShellError::message("source admitted Pattern release before actual material"))?;
            if decode(actual)?["success"] != true {
                return Err(ShellError::message("source admitted Pattern release after actual failed material"));
            }
            data.send::<FabReady<LITHO_INBOX>>(&actual.as_slice()).await?;
        }
        PatternMaterialClosed::LOGICAL_LABEL => {
            let material_status = next.recv::<PatternMaterialClosed>().await?;
            break loop {
    let next = data.offer_incoming().await?;
    match next.label() {
        ReleasePattern::LOGICAL_LABEL => {
            next.recv::<ReleasePattern>().await?;
            let actual = material.as_ref().ok_or_else(||
                ShellError::message("source admitted Pattern release before actual material"))?;
            if decode(actual)?["success"] != true {
                return Err(ShellError::message("source admitted Pattern release after actual failed material"));
            }
            data.send::<FabReady<LITHO_INBOX>>(&actual.as_slice()).await?;
        }
        PatternReadyClosed::LOGICAL_LABEL => {
            let ready_status = next.recv::<PatternReadyClosed>().await?;
            let empty: &[u8] = &[];
            data.send::<PatternReadyEof>(&empty).await?;
            data.send::<PatternReadyClosed>(&ready_status).await?;
            break (metadata_status, material_status, ready_status);
        }
        label => return Err(ShellError::message(format!("unexpected Pattern data after its actual EOF {label}"))),
    }
};
        }
        PatternReadyClosed::LOGICAL_LABEL => {
            let ready_status = next.recv::<PatternReadyClosed>().await?;
            let empty: &[u8] = &[];
            data.send::<PatternReadyEof>(&empty).await?;
            data.send::<PatternReadyClosed>(&ready_status).await?;
            break loop {
    let next = data.offer_incoming().await?;
    match next.label() {
        ClearedPattern::LOGICAL_LABEL => {
            let bytes = next.recv::<ClearedPattern>().await?.to_vec();
            actual_pattern_material.set(Some(decode(&bytes)?));
        }
        PatternFailed::LOGICAL_LABEL => {
            let bytes = next.recv::<PatternFailed>().await?.to_vec();
            actual_pattern_material.set(Some(decode(&bytes)?));
        }
        PatternMaterialClosed::LOGICAL_LABEL => {
            let material_status = next.recv::<PatternMaterialClosed>().await?;
            break (metadata_status, material_status, ready_status);
        }
        label => return Err(ShellError::message(format!("unexpected Pattern data after its actual EOF {label}"))),
    }
};
        }
        label => return Err(ShellError::message(format!("unexpected Pattern data after its actual EOF {label}"))),
    }
};
        }
        PatternMaterialClosed::LOGICAL_LABEL => {
            let material_status = next.recv::<PatternMaterialClosed>().await?;
            break loop {
    let next = data.offer_incoming().await?;
    match next.label() {
        ReleasePattern::LOGICAL_LABEL => {
            next.recv::<ReleasePattern>().await?;
            let actual = material.as_ref().ok_or_else(||
                ShellError::message("source admitted Pattern release before actual material"))?;
            if decode(actual)?["success"] != true {
                return Err(ShellError::message("source admitted Pattern release after actual failed material"));
            }
            data.send::<FabReady<LITHO_INBOX>>(&actual.as_slice()).await?;
        }
        FileExit::LOGICAL_LABEL => {
            let metadata_status = next.recv::<FileExit>().await?;
            break loop {
    let next = data.offer_incoming().await?;
    match next.label() {
        ReleasePattern::LOGICAL_LABEL => {
            next.recv::<ReleasePattern>().await?;
            let actual = material.as_ref().ok_or_else(||
                ShellError::message("source admitted Pattern release before actual material"))?;
            if decode(actual)?["success"] != true {
                return Err(ShellError::message("source admitted Pattern release after actual failed material"));
            }
            data.send::<FabReady<LITHO_INBOX>>(&actual.as_slice()).await?;
        }
        PatternReadyClosed::LOGICAL_LABEL => {
            let ready_status = next.recv::<PatternReadyClosed>().await?;
            let empty: &[u8] = &[];
            data.send::<PatternReadyEof>(&empty).await?;
            data.send::<PatternReadyClosed>(&ready_status).await?;
            break (metadata_status, material_status, ready_status);
        }
        label => return Err(ShellError::message(format!("unexpected Pattern data after its actual EOF {label}"))),
    }
};
        }
        PatternReadyClosed::LOGICAL_LABEL => {
            let ready_status = next.recv::<PatternReadyClosed>().await?;
            let empty: &[u8] = &[];
            data.send::<PatternReadyEof>(&empty).await?;
            data.send::<PatternReadyClosed>(&ready_status).await?;
            break loop {
    let next = data.offer_incoming().await?;
    match next.label() {
        FileExit::LOGICAL_LABEL => {
            let metadata_status = next.recv::<FileExit>().await?;
            break (metadata_status, material_status, ready_status);
        }
        label => {
    let view_objects = objects.each_ref().map(FileData::object);
    match label {
        protocol::LABEL_WASI_FD_PRESTAT_GET => {
            let request = next.recv::<protocol::FdPrestatGetReqMsg>().await?;
            let reply =
                protocol::FdPrestatRet(protocol::FdPrestat::new_with_errno(request.0.fd(), 0, 8));
            data.send::<protocol::FdPrestatGetRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_PRESTAT_DIR_NAME => {
            let request = next.recv::<protocol::FdPrestatDirNameReqMsg>().await?;
            let reply = protocol::FdPrestatDirNameRet(protocol::FdPrestatDirNameDone::new(
                request.0.fd(),
                b"",
                8,
            )?);
            data.send::<protocol::FdPrestatDirNameRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_PATH_OPEN => {
            let request = next.recv::<protocol::PathOpenReqMsg>().await?;
            let open = protocol::PathOpenReq::request(&request);
            let mut path = open.0.path();
            while let Some(rest) = path.strip_prefix(b"/").or_else(|| path.strip_prefix(b"./")) {
                path = rest;
            }
            let reply = if let Some(index) = view_objects.iter().position(|object| object.path() == path)
            {
                objects[index].open(request)
            } else {
                protocol::PathOpenedRet(protocol::PathOpened::new(0, 44))
            };
            data.send::<protocol::PathOpenRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_WRITE_OBJECT => {
            let request = next.recv::<protocol::FdWriteObjectReqMsg>().await?;
            let fd = protocol::FdWriteObjectReq::request(&request).0.fd();
            let reply =
                if let Some(index) = view_objects.iter().position(|object| object.fd().fd() == fd) {
                    objects[index].write(request)?
                } else {
                    protocol::FdWriteDoneRet(protocol::FdWriteDone::new_with_errno(fd, 0, 8))
                };
            data.send::<protocol::FdWriteObjectRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_FDSTAT_GET => {
            let request = next.recv::<protocol::FdFdstatGetReqMsg>().await?;
            let reply = ChoreoFsObjectSet::new(view_objects)
                .choreofs()
                .fd_fdstat_get(request);
            data.send::<protocol::FdFdstatGetRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_FILESTAT_GET => {
            let request = next.recv::<protocol::FdFilestatGetReqMsg>().await?;
            let material: [_; 1] = core::array::from_fn(|i| {
                ChoreoFsObject::read_write(
                    view_objects[i].path(),
                    view_objects[i].object(),
                    view_objects[i].fd(),
                    &objects[i].bytes,
                    protocol::FdBinding {
                        read: Some(protocol::FdReadRow::Base),
                        write: Some(protocol::FdWriteRow::Object),
                        readdir: None,
                    },
                )
            });
            let reply = ChoreoFsObjectSet::new(material)
                .choreofs()
                .fd_filestat_get(request);
            data.send::<protocol::FdFilestatGetRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_PATH_FILESTAT_GET => {
            let request = next.recv::<protocol::PathFilestatGetReqMsg>().await?;
            let material: [_; 1] = core::array::from_fn(|i| {
                ChoreoFsObject::read_write(
                    view_objects[i].path(),
                    view_objects[i].object(),
                    view_objects[i].fd(),
                    &objects[i].bytes,
                    protocol::FdBinding {
                        read: Some(protocol::FdReadRow::Base),
                        write: Some(protocol::FdWriteRow::Object),
                        readdir: None,
                    },
                )
            });
            let reply = ChoreoFsObjectSet::new(material)
                .choreofs()
                .path_filestat_get(request);
            data.send::<protocol::PathFilestatGetRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_CLOSE => {
            let request = next.recv::<protocol::FdCloseReqMsg>().await?;
            let reply = ChoreoFsObjectSet::new(view_objects).choreofs().fd_close(request);
            data.send::<protocol::FdCloseRetMsg>(&reply).await?;
        }
        label => {
            return Err(ShellError::message(format!(
                "unexpected file metadata request {label}"
            )));
        }
    }

        }
    }
};
        }
        label => {
    let view_objects = objects.each_ref().map(FileData::object);
    match label {
        protocol::LABEL_WASI_FD_PRESTAT_GET => {
            let request = next.recv::<protocol::FdPrestatGetReqMsg>().await?;
            let reply =
                protocol::FdPrestatRet(protocol::FdPrestat::new_with_errno(request.0.fd(), 0, 8));
            data.send::<protocol::FdPrestatGetRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_PRESTAT_DIR_NAME => {
            let request = next.recv::<protocol::FdPrestatDirNameReqMsg>().await?;
            let reply = protocol::FdPrestatDirNameRet(protocol::FdPrestatDirNameDone::new(
                request.0.fd(),
                b"",
                8,
            )?);
            data.send::<protocol::FdPrestatDirNameRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_PATH_OPEN => {
            let request = next.recv::<protocol::PathOpenReqMsg>().await?;
            let open = protocol::PathOpenReq::request(&request);
            let mut path = open.0.path();
            while let Some(rest) = path.strip_prefix(b"/").or_else(|| path.strip_prefix(b"./")) {
                path = rest;
            }
            let reply = if let Some(index) = view_objects.iter().position(|object| object.path() == path)
            {
                objects[index].open(request)
            } else {
                protocol::PathOpenedRet(protocol::PathOpened::new(0, 44))
            };
            data.send::<protocol::PathOpenRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_WRITE_OBJECT => {
            let request = next.recv::<protocol::FdWriteObjectReqMsg>().await?;
            let fd = protocol::FdWriteObjectReq::request(&request).0.fd();
            let reply =
                if let Some(index) = view_objects.iter().position(|object| object.fd().fd() == fd) {
                    objects[index].write(request)?
                } else {
                    protocol::FdWriteDoneRet(protocol::FdWriteDone::new_with_errno(fd, 0, 8))
                };
            data.send::<protocol::FdWriteObjectRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_FDSTAT_GET => {
            let request = next.recv::<protocol::FdFdstatGetReqMsg>().await?;
            let reply = ChoreoFsObjectSet::new(view_objects)
                .choreofs()
                .fd_fdstat_get(request);
            data.send::<protocol::FdFdstatGetRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_FILESTAT_GET => {
            let request = next.recv::<protocol::FdFilestatGetReqMsg>().await?;
            let material: [_; 1] = core::array::from_fn(|i| {
                ChoreoFsObject::read_write(
                    view_objects[i].path(),
                    view_objects[i].object(),
                    view_objects[i].fd(),
                    &objects[i].bytes,
                    protocol::FdBinding {
                        read: Some(protocol::FdReadRow::Base),
                        write: Some(protocol::FdWriteRow::Object),
                        readdir: None,
                    },
                )
            });
            let reply = ChoreoFsObjectSet::new(material)
                .choreofs()
                .fd_filestat_get(request);
            data.send::<protocol::FdFilestatGetRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_PATH_FILESTAT_GET => {
            let request = next.recv::<protocol::PathFilestatGetReqMsg>().await?;
            let material: [_; 1] = core::array::from_fn(|i| {
                ChoreoFsObject::read_write(
                    view_objects[i].path(),
                    view_objects[i].object(),
                    view_objects[i].fd(),
                    &objects[i].bytes,
                    protocol::FdBinding {
                        read: Some(protocol::FdReadRow::Base),
                        write: Some(protocol::FdWriteRow::Object),
                        readdir: None,
                    },
                )
            });
            let reply = ChoreoFsObjectSet::new(material)
                .choreofs()
                .path_filestat_get(request);
            data.send::<protocol::PathFilestatGetRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_CLOSE => {
            let request = next.recv::<protocol::FdCloseReqMsg>().await?;
            let reply = ChoreoFsObjectSet::new(view_objects).choreofs().fd_close(request);
            data.send::<protocol::FdCloseRetMsg>(&reply).await?;
        }
        label => {
            return Err(ShellError::message(format!(
                "unexpected file metadata request {label}"
            )));
        }
    }

        }
    }
};
        }
        PatternReadyClosed::LOGICAL_LABEL => {
            let ready_status = next.recv::<PatternReadyClosed>().await?;
            let empty: &[u8] = &[];
            data.send::<PatternReadyEof>(&empty).await?;
            data.send::<PatternReadyClosed>(&ready_status).await?;
            break loop {
    let next = data.offer_incoming().await?;
    match next.label() {
        ClearedPattern::LOGICAL_LABEL => {
            let bytes = next.recv::<ClearedPattern>().await?.to_vec();
            actual_pattern_material.set(Some(decode(&bytes)?));
        }
        PatternFailed::LOGICAL_LABEL => {
            let bytes = next.recv::<PatternFailed>().await?.to_vec();
            actual_pattern_material.set(Some(decode(&bytes)?));
        }
        FileExit::LOGICAL_LABEL => {
            let metadata_status = next.recv::<FileExit>().await?;
            break loop {
    let next = data.offer_incoming().await?;
    match next.label() {
        ClearedPattern::LOGICAL_LABEL => {
            let bytes = next.recv::<ClearedPattern>().await?.to_vec();
            actual_pattern_material.set(Some(decode(&bytes)?));
        }
        PatternFailed::LOGICAL_LABEL => {
            let bytes = next.recv::<PatternFailed>().await?.to_vec();
            actual_pattern_material.set(Some(decode(&bytes)?));
        }
        PatternMaterialClosed::LOGICAL_LABEL => {
            let material_status = next.recv::<PatternMaterialClosed>().await?;
            break (metadata_status, material_status, ready_status);
        }
        label => return Err(ShellError::message(format!("unexpected Pattern data after its actual EOF {label}"))),
    }
};
        }
        PatternMaterialClosed::LOGICAL_LABEL => {
            let material_status = next.recv::<PatternMaterialClosed>().await?;
            break loop {
    let next = data.offer_incoming().await?;
    match next.label() {
        FileExit::LOGICAL_LABEL => {
            let metadata_status = next.recv::<FileExit>().await?;
            break (metadata_status, material_status, ready_status);
        }
        label => {
    let view_objects = objects.each_ref().map(FileData::object);
    match label {
        protocol::LABEL_WASI_FD_PRESTAT_GET => {
            let request = next.recv::<protocol::FdPrestatGetReqMsg>().await?;
            let reply =
                protocol::FdPrestatRet(protocol::FdPrestat::new_with_errno(request.0.fd(), 0, 8));
            data.send::<protocol::FdPrestatGetRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_PRESTAT_DIR_NAME => {
            let request = next.recv::<protocol::FdPrestatDirNameReqMsg>().await?;
            let reply = protocol::FdPrestatDirNameRet(protocol::FdPrestatDirNameDone::new(
                request.0.fd(),
                b"",
                8,
            )?);
            data.send::<protocol::FdPrestatDirNameRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_PATH_OPEN => {
            let request = next.recv::<protocol::PathOpenReqMsg>().await?;
            let open = protocol::PathOpenReq::request(&request);
            let mut path = open.0.path();
            while let Some(rest) = path.strip_prefix(b"/").or_else(|| path.strip_prefix(b"./")) {
                path = rest;
            }
            let reply = if let Some(index) = view_objects.iter().position(|object| object.path() == path)
            {
                objects[index].open(request)
            } else {
                protocol::PathOpenedRet(protocol::PathOpened::new(0, 44))
            };
            data.send::<protocol::PathOpenRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_WRITE_OBJECT => {
            let request = next.recv::<protocol::FdWriteObjectReqMsg>().await?;
            let fd = protocol::FdWriteObjectReq::request(&request).0.fd();
            let reply =
                if let Some(index) = view_objects.iter().position(|object| object.fd().fd() == fd) {
                    objects[index].write(request)?
                } else {
                    protocol::FdWriteDoneRet(protocol::FdWriteDone::new_with_errno(fd, 0, 8))
                };
            data.send::<protocol::FdWriteObjectRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_FDSTAT_GET => {
            let request = next.recv::<protocol::FdFdstatGetReqMsg>().await?;
            let reply = ChoreoFsObjectSet::new(view_objects)
                .choreofs()
                .fd_fdstat_get(request);
            data.send::<protocol::FdFdstatGetRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_FILESTAT_GET => {
            let request = next.recv::<protocol::FdFilestatGetReqMsg>().await?;
            let material: [_; 1] = core::array::from_fn(|i| {
                ChoreoFsObject::read_write(
                    view_objects[i].path(),
                    view_objects[i].object(),
                    view_objects[i].fd(),
                    &objects[i].bytes,
                    protocol::FdBinding {
                        read: Some(protocol::FdReadRow::Base),
                        write: Some(protocol::FdWriteRow::Object),
                        readdir: None,
                    },
                )
            });
            let reply = ChoreoFsObjectSet::new(material)
                .choreofs()
                .fd_filestat_get(request);
            data.send::<protocol::FdFilestatGetRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_PATH_FILESTAT_GET => {
            let request = next.recv::<protocol::PathFilestatGetReqMsg>().await?;
            let material: [_; 1] = core::array::from_fn(|i| {
                ChoreoFsObject::read_write(
                    view_objects[i].path(),
                    view_objects[i].object(),
                    view_objects[i].fd(),
                    &objects[i].bytes,
                    protocol::FdBinding {
                        read: Some(protocol::FdReadRow::Base),
                        write: Some(protocol::FdWriteRow::Object),
                        readdir: None,
                    },
                )
            });
            let reply = ChoreoFsObjectSet::new(material)
                .choreofs()
                .path_filestat_get(request);
            data.send::<protocol::PathFilestatGetRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_CLOSE => {
            let request = next.recv::<protocol::FdCloseReqMsg>().await?;
            let reply = ChoreoFsObjectSet::new(view_objects).choreofs().fd_close(request);
            data.send::<protocol::FdCloseRetMsg>(&reply).await?;
        }
        label => {
            return Err(ShellError::message(format!(
                "unexpected file metadata request {label}"
            )));
        }
    }

        }
    }
};
        }
        label => {
    let view_objects = objects.each_ref().map(FileData::object);
    match label {
        protocol::LABEL_WASI_FD_PRESTAT_GET => {
            let request = next.recv::<protocol::FdPrestatGetReqMsg>().await?;
            let reply =
                protocol::FdPrestatRet(protocol::FdPrestat::new_with_errno(request.0.fd(), 0, 8));
            data.send::<protocol::FdPrestatGetRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_PRESTAT_DIR_NAME => {
            let request = next.recv::<protocol::FdPrestatDirNameReqMsg>().await?;
            let reply = protocol::FdPrestatDirNameRet(protocol::FdPrestatDirNameDone::new(
                request.0.fd(),
                b"",
                8,
            )?);
            data.send::<protocol::FdPrestatDirNameRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_PATH_OPEN => {
            let request = next.recv::<protocol::PathOpenReqMsg>().await?;
            let open = protocol::PathOpenReq::request(&request);
            let mut path = open.0.path();
            while let Some(rest) = path.strip_prefix(b"/").or_else(|| path.strip_prefix(b"./")) {
                path = rest;
            }
            let reply = if let Some(index) = view_objects.iter().position(|object| object.path() == path)
            {
                objects[index].open(request)
            } else {
                protocol::PathOpenedRet(protocol::PathOpened::new(0, 44))
            };
            data.send::<protocol::PathOpenRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_WRITE_OBJECT => {
            let request = next.recv::<protocol::FdWriteObjectReqMsg>().await?;
            let fd = protocol::FdWriteObjectReq::request(&request).0.fd();
            let reply =
                if let Some(index) = view_objects.iter().position(|object| object.fd().fd() == fd) {
                    objects[index].write(request)?
                } else {
                    protocol::FdWriteDoneRet(protocol::FdWriteDone::new_with_errno(fd, 0, 8))
                };
            data.send::<protocol::FdWriteObjectRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_FDSTAT_GET => {
            let request = next.recv::<protocol::FdFdstatGetReqMsg>().await?;
            let reply = ChoreoFsObjectSet::new(view_objects)
                .choreofs()
                .fd_fdstat_get(request);
            data.send::<protocol::FdFdstatGetRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_FILESTAT_GET => {
            let request = next.recv::<protocol::FdFilestatGetReqMsg>().await?;
            let material: [_; 1] = core::array::from_fn(|i| {
                ChoreoFsObject::read_write(
                    view_objects[i].path(),
                    view_objects[i].object(),
                    view_objects[i].fd(),
                    &objects[i].bytes,
                    protocol::FdBinding {
                        read: Some(protocol::FdReadRow::Base),
                        write: Some(protocol::FdWriteRow::Object),
                        readdir: None,
                    },
                )
            });
            let reply = ChoreoFsObjectSet::new(material)
                .choreofs()
                .fd_filestat_get(request);
            data.send::<protocol::FdFilestatGetRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_PATH_FILESTAT_GET => {
            let request = next.recv::<protocol::PathFilestatGetReqMsg>().await?;
            let material: [_; 1] = core::array::from_fn(|i| {
                ChoreoFsObject::read_write(
                    view_objects[i].path(),
                    view_objects[i].object(),
                    view_objects[i].fd(),
                    &objects[i].bytes,
                    protocol::FdBinding {
                        read: Some(protocol::FdReadRow::Base),
                        write: Some(protocol::FdWriteRow::Object),
                        readdir: None,
                    },
                )
            });
            let reply = ChoreoFsObjectSet::new(material)
                .choreofs()
                .path_filestat_get(request);
            data.send::<protocol::PathFilestatGetRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_CLOSE => {
            let request = next.recv::<protocol::FdCloseReqMsg>().await?;
            let reply = ChoreoFsObjectSet::new(view_objects).choreofs().fd_close(request);
            data.send::<protocol::FdCloseRetMsg>(&reply).await?;
        }
        label => {
            return Err(ShellError::message(format!(
                "unexpected file metadata request {label}"
            )));
        }
    }

        }
    }
};
        }
        label => {
    let view_objects = objects.each_ref().map(FileData::object);
    match label {
        protocol::LABEL_WASI_FD_PRESTAT_GET => {
            let request = next.recv::<protocol::FdPrestatGetReqMsg>().await?;
            let reply =
                protocol::FdPrestatRet(protocol::FdPrestat::new_with_errno(request.0.fd(), 0, 8));
            data.send::<protocol::FdPrestatGetRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_PRESTAT_DIR_NAME => {
            let request = next.recv::<protocol::FdPrestatDirNameReqMsg>().await?;
            let reply = protocol::FdPrestatDirNameRet(protocol::FdPrestatDirNameDone::new(
                request.0.fd(),
                b"",
                8,
            )?);
            data.send::<protocol::FdPrestatDirNameRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_PATH_OPEN => {
            let request = next.recv::<protocol::PathOpenReqMsg>().await?;
            let open = protocol::PathOpenReq::request(&request);
            let mut path = open.0.path();
            while let Some(rest) = path.strip_prefix(b"/").or_else(|| path.strip_prefix(b"./")) {
                path = rest;
            }
            let reply = if let Some(index) = view_objects.iter().position(|object| object.path() == path)
            {
                objects[index].open(request)
            } else {
                protocol::PathOpenedRet(protocol::PathOpened::new(0, 44))
            };
            data.send::<protocol::PathOpenRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_WRITE_OBJECT => {
            let request = next.recv::<protocol::FdWriteObjectReqMsg>().await?;
            let fd = protocol::FdWriteObjectReq::request(&request).0.fd();
            let reply =
                if let Some(index) = view_objects.iter().position(|object| object.fd().fd() == fd) {
                    objects[index].write(request)?
                } else {
                    protocol::FdWriteDoneRet(protocol::FdWriteDone::new_with_errno(fd, 0, 8))
                };
            data.send::<protocol::FdWriteObjectRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_FDSTAT_GET => {
            let request = next.recv::<protocol::FdFdstatGetReqMsg>().await?;
            let reply = ChoreoFsObjectSet::new(view_objects)
                .choreofs()
                .fd_fdstat_get(request);
            data.send::<protocol::FdFdstatGetRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_FILESTAT_GET => {
            let request = next.recv::<protocol::FdFilestatGetReqMsg>().await?;
            let material: [_; 1] = core::array::from_fn(|i| {
                ChoreoFsObject::read_write(
                    view_objects[i].path(),
                    view_objects[i].object(),
                    view_objects[i].fd(),
                    &objects[i].bytes,
                    protocol::FdBinding {
                        read: Some(protocol::FdReadRow::Base),
                        write: Some(protocol::FdWriteRow::Object),
                        readdir: None,
                    },
                )
            });
            let reply = ChoreoFsObjectSet::new(material)
                .choreofs()
                .fd_filestat_get(request);
            data.send::<protocol::FdFilestatGetRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_PATH_FILESTAT_GET => {
            let request = next.recv::<protocol::PathFilestatGetReqMsg>().await?;
            let material: [_; 1] = core::array::from_fn(|i| {
                ChoreoFsObject::read_write(
                    view_objects[i].path(),
                    view_objects[i].object(),
                    view_objects[i].fd(),
                    &objects[i].bytes,
                    protocol::FdBinding {
                        read: Some(protocol::FdReadRow::Base),
                        write: Some(protocol::FdWriteRow::Object),
                        readdir: None,
                    },
                )
            });
            let reply = ChoreoFsObjectSet::new(material)
                .choreofs()
                .path_filestat_get(request);
            data.send::<protocol::PathFilestatGetRetMsg>(&reply).await?;
        }
        protocol::LABEL_WASI_FD_CLOSE => {
            let request = next.recv::<protocol::FdCloseReqMsg>().await?;
            let reply = ChoreoFsObjectSet::new(view_objects).choreofs().fd_close(request);
            data.send::<protocol::FdCloseRetMsg>(&reply).await?;
        }
        label => {
            return Err(ShellError::message(format!(
                "unexpected file metadata request {label}"
            )));
        }
    }

        }
    }
};
    if metadata_status != material_status || material_status != ready_status {
        return Err(ShellError::message("Pattern data closures differ from the same actual guest Exit"));
    }
    Ok::<_, ShellError>(data)
};

            }.await?;
            Ok::<_, ShellError>(values)
        };
    }.await?;
    Ok::<_, ShellError>(values)
};
            async {
                // Literal bindings for the complete physical67 localside, inserted directly
// at the original consumer scope. No helper owns or polls these Endpoints.
let mut owned_stepper = Some(stepper);
let mut owned_stage = Some(stage);
let mut owned_power = Some(power);
let mut resident_work: Option<hibana::Endpoint<'_, ETCH_RESIDENT>> = None;
let mut resident_ready: Option<hibana::Endpoint<'_, ETCH_RESIDENT>> = None;
let mut resident_stress_request: Option<ResourceReceipt<'static, InstrumentRequest<FILM_STRESS>>> = None;
let mut resident_stress_reply: Option<choreofix::shell::imp::bus::Reply<'_>> = None;
let mut profile_arguments: Option<InstrumentRequest<ETCH_PROFILE>> = None;
let mut exposure_status: Option<i32> = None;
let mut exposure_reply: Option<choreofix::shell::imp::bus::Reply<'_>> = None;
let mut exposure_arguments: Option<serde_json::Value> = None;
let mut exposure_publication_payload: Option<(Vec<u8>, serde_json::Value)> = None;
let mut exposure_completed: Option<serde_json::Value> = None;
let mut actual_dose: Option<Vec<u8>> = None;
let mut actual_profile: Option<serde_json::Value> = None;
let mut returned_deposition_inlet = None;


                let mut dep_guest_until_exit =         async move {
            let [
                mut request,
                mut result,
                mut sample,
                mut reading,
                mut alignment,
                mut aligned,
                mut release,
                mut validation_request,
                mut validation,
                mut disposition_request,
                mut disposition,
                mut verify,
                mut verified,
                mut datum,
                mut datum_result,
            ] = [(); 15].map(|_| owner_guest_buffer());
            let file = ChoreoFsFile::new(deposition_files[0], deposition_inbox)
                .write_as::<Growth>(&mut request)
                .read_as::<(ReadGrown, Grown)>(&mut result)
                .file(deposition_files[1])?
                .write_as::<Rate>(&mut sample)
                .read_as::<RateResult>(&mut reading)
                .file(deposition_files[2])?
                .write_as::<ReadAlignment>(&mut alignment)
                .read_as::<(ReadAlignmentResult, AlignmentReading)>(&mut aligned)
                .file(deposition_files[3])?
                .write_as::<ReleaseFilm>(&mut release)
                .file(deposition_files[4])?
                .write_as::<ReadFabricationValidation<CONFIRM_DEP>>(&mut validation_request)
                .read_as::<FabricationValidation<CONFIRM_DEP>>(&mut validation)
                .file(deposition_files[5])?
                .write_as::<ReadDisposition<DEP_DISPOSITION>>(&mut disposition_request)
                .read_as::<LotDisposition<DEP_DISPOSITION>>(&mut disposition);
            let finishing = ChoreoFsFile::new(deposition_files[6], thickness_inbox)
                .write_as::<Dimension<THICKNESS_VERIFICATION>>(&mut verify)
                .read_as::<Reading<THICKNESS_VERIFICATION>>(&mut verified)
                .file(deposition_files[7])?
                .write_as::<Dimension<REFERENCE_DATUM>>(&mut datum)
                .read_as::<Reading<REFERENCE_DATUM>>(&mut datum_result);
            let mounts = ChoreoFsFiles::new(depositor).file(file)?.file(finishing)?;
            let mut memory = owner_guest_buffer();
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(module, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run().await?;
            let status = exit.status() as i32;
            let (depositor, (finishing, (file, ()))) = mounts.into_parts();
            let inlet = file.into_endpoint();
            let finishing = finishing.into_endpoint();
            Ok::<_, ShellError>((depositor, finishing, inlet, status))
        };


let (mut depositor, mut finishing, mut inlet, deposition_status) = loop {
    let (guest_values, owner_values) = hibana_runtime::race(
        async { Ok::<_, ShellError>((Some((&mut dep_guest_until_exit).await?), None)) },
        async { Ok::<_, ShellError>((None, Some(// Each Some contains an actual branch or physical reply. Losing offers are
// cancelled by the existing race before any owned Endpoint is moved.
hibana_runtime::race(
    async {
        match exposure_reply.as_mut() {
            Some(reply) => Ok::<_, ShellError>((None, None, None, None,
                Some(reply.await), None)),
            None => core::future::pending().await,
        }
    },
    hibana_runtime::race(
        async {
            match resident_stress_reply.as_mut() {
                Some(reply) => Ok::<_, ShellError>((None, None, None, None,
                    None, Some(reply.await))),
                None => core::future::pending().await,
            }
        },
        hibana_runtime::race(
            async {
                Ok::<_, ShellError>((Some(cvd_operator.offer().await?),
                    None, None, None, None, None))
            },
            hibana_runtime::race(
                async {
                    match owned_stepper.as_mut() {
                        Some(actual) => {
                            let branch = if exposure_publication_payload.is_some() {
                                actual.offer_with_send::<ExposurePublication>().await?
                            } else {
                                actual.offer_with_send::<()>().await?
                            };
                            Ok::<_, ShellError>((None, Some(branch), None,
                                None, None, None))
                        }
                        None => core::future::pending().await,
                    }
                },
                hibana_runtime::race(
                    async {
                        match owned_power.as_mut() {
                            Some(actual) => {
                                let branch = if profile_arguments.is_some() {
                                    actual.offer_with_send::<Profile>().await?
                                } else {
                                    actual.offer_with_send::<()>().await?
                                };
                                Ok::<_, ShellError>((None, None, Some(branch),
                                    None, None, None))
                            }
                            None => core::future::pending().await,
                        }
                    },
                    async {
                        match resident_work.as_mut() {
                            Some(actual) => Ok::<_, ShellError>((None, None,
                                None, Some(actual.offer().await?), None, None)),
                            None => core::future::pending().await,
                        }
                    },
                ),
            ),
        ),
    ),
).await?))) },
    ).await?;
    if let Some(values) = guest_values {
        drop(owner_values);
        break values;
    }
    let (owner_branch, stepper_branch, mut power_branch, mut resident_branch,
        exposure_result, stress_result) = owner_values.ok_or_else(||
            ShellError::message("missing physical owner operation before DEP Exit"))?;
    // Literal consumer segment; HEAD_CUT is substituted at its two lexical sites.
if let Some(result) = exposure_result {
    drop((owner_branch, stepper_branch, power_branch, resident_branch));
    drop(exposure_reply.take());
    let arguments = exposure_arguments.take().ok_or_else(||
        ShellError::message("physical E reply lost its actual arguments"))?;
    let bytes = encode(&result)?;
    let completed = physical_completion(arguments, result);
    if exposure_publication_payload.replace((bytes, completed)).is_some() {
        return Err(ShellError::message("duplicate actual E publication payload"));
    }
    continue;
}
if let Some(result) = stress_result {
    drop((owner_branch, stepper_branch, power_branch, resident_branch));
    drop(resident_stress_reply.take());
    let actual = resident_work.as_mut().ok_or_else(||
        ShellError::message("Stress reply lost its actual50 Endpoint"))?;
    let bytes = encode(&result)?;
    if result["success"] == true {
        let passed = ReviewReply::from_bytes(&bytes)?;
        actual.send::<StressPassed>(&passed).await?;
        actual.send::<EtchCalibrated>(&passed).await?;
        actual.send::<StressReading>(&bytes.as_slice()).await?;
        let actual = resident_work.take().ok_or_else(||
            ShellError::message("completed Stress lost its actual50 Endpoint"))?;
        if resident_ready.replace(actual).is_some() {
            return Err(ShellError::message("duplicate completed actual50"));
        }
    } else {
        actual.send::<StressFailed>(&ReviewReply::from_bytes(&bytes)?).await?;
        actual.send::<StressReading>(&bytes.as_slice()).await?;
    }
    continue;
}
if let Some(next) = owner_branch {
    drop((stepper_branch, power_branch, resident_branch));
    if next.is::<Loan<STEPPER>>() {
        if let Some(actual) = owned_stepper.take() {
            next.send::<Loan<STEPPER>>(actual).await?;
        } else {
            owned_stepper = Some(next.recv::<Loan<STEPPER>>().await?);
        }
    } else if next.is::<Loan<STAGE>>() {
        if let Some(actual) = owned_stage.take() {
            next.send::<Loan<STAGE>>(actual).await?;
        } else {
            owned_stage = Some(next.recv::<Loan<STAGE>>().await?);
        }
    } else if next.is::<Loan<ETCH_POWER>>() {
        if let Some(actual) = owned_power.take() {
            next.send::<Loan<ETCH_POWER>>(actual).await?;
        } else {
            owned_power = Some(next.recv::<Loan<ETCH_POWER>>().await?);
        }
    } else if next.is::<Loan<DEP_INBOX>>() {
        return Err(ShellError::message("actual14 handback preceded the original DEP guest Exit"));
    } else if next.is::<EtcherPowerClosed>() {
        next.recv::<EtcherPowerClosed>().await?;
    } else if next.is::<ReferenceChecksClosed>() {
        next.recv::<ReferenceChecksClosed>().await?;
    } else if next.is::<Loan<PATTERN_READY_FILE>>() {
        return Err(ShellError::message("actual68 preceded the original DEP guest Exit"));
    } else {
        return Err(ShellError::message("unexpected typed physical67 operation"));
    }
    continue;
}
if power_branch.is_some() {
    let next = power_branch.take().ok_or_else(|| ShellError::message("missing actual45 branch"))?;
    drop(power_branch);
    drop((stepper_branch, resident_branch));
    if next.is::<EtchResidentTransfer>() {
        if let Some(actual) = resident_ready.take() {
            next.send::<EtchResidentTransfer>(actual).await?;
        } else {
            if resident_work.is_some() {
                return Err(ShellError::message("second actual50 while original work remains"));
            }
            resident_work = Some(next.recv::<EtchResidentTransfer>().await?);
        }
    } else if next.is::<Profile>() {
        if let Some(args) = profile_arguments.take() {
            next.send::<Profile>(&args).await?;
        } else {
            let request = next.recv::<Profile>().await?;
            let args = InstrumentRequest::<ETCH_PROFILE>::try_from(request.as_bytes())?;
            owned_power.as_mut().ok_or_else(|| ShellError::message("missing actual45"))?
                .send::<ChamberPermit<ETCH_PROFILE>>(&args).await?;
            profile_arguments = Some(args);
        }
    } else if next.is::<ProfilePassed>() {
        next.recv::<ProfilePassed>().await?;
    } else if next.is::<ProfileFailed>() {
        next.recv::<ProfileFailed>().await?;
    } else if next.is::<ReactiveEtch>() {
        let request = next.recv::<ReactiveEtch>().await?;
        let args = InstrumentRequest::<REACTIVE_ION_ETCH>::try_from(request.as_bytes())?;
        owned_power.as_mut().ok_or_else(|| ShellError::message("missing actual45"))?
            .send::<ChamberPermit<REACTIVE_ION_ETCH>>(&args).await?;
    } else if next.is::<EtchFailed>() {
        next.recv::<EtchFailed>().await?;
    } else if next.is::<EtchLoaded>() {
        next.recv::<EtchLoaded>().await?;
    } else if next.is::<OverlayReceipt>() {
        next.recv::<OverlayReceipt>().await?;
    } else if next.is::<Uniformity>() {
        let request = next.recv::<Uniformity>().await?;
        let args = InstrumentRequest::<ETCH_CHAMBER>::try_from(request.as_bytes())?;
        owned_power.as_mut().ok_or_else(|| ShellError::message("missing actual45"))?
            .send::<ChamberPermit<ETCH_CHAMBER>>(&args).await?;
    } else if next.is::<OverlayMissing>() {
        let bytes = next.recv::<OverlayMissing>().await?.to_vec();
        owned_power.as_mut().ok_or_else(|| ShellError::message("missing actual45"))?
            .send::<OverlayMissing>(&ReviewReply::from_bytes(&bytes)?).await?;
    } else if next.is::<PatternMaterialClosed>() {
        let status = next.recv::<PatternMaterialClosed>().await?;
        owned_power.as_mut().ok_or_else(|| ShellError::message("missing actual45"))?
            .send::<PatternMaterialClosed>(&status).await?;
    } else {
        return Err(ShellError::message("unexpected typed actual45 operation"));
    }
    continue;
}
if resident_branch.is_some() {
    let next = resident_branch.take().ok_or_else(|| ShellError::message("missing actual50 branch"))?;
    drop(resident_branch);
    drop(stepper_branch);
    if next.is::<MonitorRequest<ETCH_RATE>>() {
        let request = next.recv::<MonitorRequest<ETCH_RATE>>().await?;
        let args = InstrumentRequest::<ETCH_RATE>::try_from(request.as_bytes())?;
        resident_work.as_mut().ok_or_else(|| ShellError::message("missing actual50"))?
            .send::<MonitorRequest<ETCH_RATE>>(&args).await?;
    } else if next.is::<MonitorReading<ETCH_RATE>>() {
        let bytes = next.recv::<MonitorReading<ETCH_RATE>>().await?.to_vec();
        let actual = resident_work.as_mut().ok_or_else(|| ShellError::message("missing actual50"))?;
        if decode(&bytes)?["success"] == true {
            actual.send::<EtchRatePassed>(&ReviewReply::from_bytes(&bytes)?).await?;
        } else {
            actual.send::<EtchRateFailed>(&ReviewReply::from_bytes(&bytes)?).await?;
        }
    } else if next.is::<Stress>() {
        let request = ResourceReceipt::retain(next.recv::<Stress>().await?);
        let args = InstrumentRequest::<FILM_STRESS>::try_from(request.as_bytes())?;
        resident_work.as_mut().ok_or_else(|| ShellError::message("missing actual50"))?
            .send::<Stress>(&args).await?;
        if resident_stress_request.replace(request).is_some() {
            return Err(ShellError::message("duplicate retained actual Stress request"));
        }
    } else if next.is::<ChamberPermit<FILM_STRESS>>() {
        let permit = next.recv::<ChamberPermit<FILM_STRESS>>().await?;
        let request = resident_stress_request.take().ok_or_else(||
            ShellError::message("Stress permit has no actual retained request"))?;
        if resident_stress_reply.replace(effects.submit_resources([request, permit.into()])?).is_some() {
            return Err(ShellError::message("overlapping actual Stress replies"));
        }
    } else {
        return Err(ShellError::message("unexpected typed actual50 operation"));
    }
    continue;
}
let next = stepper_branch.ok_or_else(|| ShellError::message("missing physical owner selection"))?;
if next.is::<ExposurePublication>() {
    let (bytes, completed) = exposure_publication_payload.take().ok_or_else(||
        ShellError::message("actual242 has no completed physical E payload"))?;
    next.send::<ExposurePublication>(&bytes.as_slice()).await?;
    actual_exposure_publication.set(Some(completed.clone()));
    if exposure_completed.replace(completed).is_some() {
        return Err(ShellError::message("duplicate unfinished actual E completion"));
    }
} else {
            match next.label() {
            AlignmentInputClosed::LOGICAL_LABEL => {
                let status = next.recv::<AlignmentInputClosed>().await?;
                owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.send::<AlignmentInputClosed>(&status).await?;
            }
            ReadAlignment::LOGICAL_LABEL => {
                let request = next.recv::<ReadAlignment>().await?;
                let args = InstrumentRequest::<DEPOSITOR_ALIGNMENT>::try_from(request.as_bytes())?;
                owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.send::<ReadAlignment>(&args).await?;
                // The real67 offers select the original6/8 transfers.
                // Retain both actual Endpoints until the source selects them.
            }
            ValidationPublished::LOGICAL_LABEL => { next.recv::<ValidationPublished>().await?; }
            ValidationRefused::LOGICAL_LABEL => { next.recv::<ValidationRefused>().await?; }
            ReferenceValidationRefused::LOGICAL_LABEL => { next.recv::<ReferenceValidationRefused>().await?; }
            CdValidationRefused::LOGICAL_LABEL => { next.recv::<CdValidationRefused>().await?; }
            ThicknessValidationRefused::LOGICAL_LABEL => { next.recv::<ThicknessValidationRefused>().await?; }
            ReferenceClosed::LOGICAL_LABEL => {
                let status = next.recv::<ReferenceClosed>().await?;
                owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.send::<ReferenceClosed>(&status).await?;
            }
            CdClosed::LOGICAL_LABEL => {
                let status = next.recv::<CdClosed>().await?;
                owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.send::<CdClosed>(&status).await?;
            }
            ThicknessClosed::LOGICAL_LABEL => {
                let status = next.recv::<ThicknessClosed>().await?;
                owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.send::<ThicknessClosed>(&status).await?;
            }
            Exit::LOGICAL_LABEL => { exposure_status = Some(next.recv::<Exit>().await?); }
            ValidationPublicationsClosed::LOGICAL_LABEL => { next.recv::<ValidationPublicationsClosed>().await?; }
            FINAL_CD => {
                next.recv::<Dimension<FINAL_CD>>().await?;
                let stage = owned_stage.take().ok_or_else(|| ShellError::message("actual CD has no owned Stage8"))?;
                owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.send::<CdStage>(stage).await?;
            }
            THICKNESS_VERIFICATION => {
                next.recv::<Dimension<THICKNESS_VERIFICATION>>().await?;
                let stage = owned_stage.take().ok_or_else(|| ShellError::message("actual thickness has no owned Stage8"))?;
                owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.send::<ThicknessStage>(stage).await?;
            }
            ThicknessReady::LOGICAL_LABEL => { next.recv::<ThicknessReady>().await?; }
            ThicknessDenied::LOGICAL_LABEL => { next.recv::<ThicknessDenied>().await?; }
            DatumPassed::LOGICAL_LABEL => { next.recv::<DatumPassed>().await?; }
            DatumFailed::LOGICAL_LABEL => { next.recv::<DatumFailed>().await?; }
            Mount::LOGICAL_LABEL => {
                next.recv::<Mount>().await?;
                let stage = owned_stage.take().ok_or_else(|| ShellError::message("actual reference mount has no owned Stage8"))?;
                owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.send::<ReferenceStage>(stage).await?;
            }
            ReferenceMounted::LOGICAL_LABEL => { next.recv::<ReferenceMounted>().await?; }
            ReferenceDenied::LOGICAL_LABEL => { next.recv::<ReferenceDenied>().await?; }
            OverlayPassed::LOGICAL_LABEL => { next.recv::<OverlayPassed>().await?; }
            OverlayFailed::LOGICAL_LABEL => { next.recv::<OverlayFailed>().await?; }
            Expose::LOGICAL_LABEL => {
                let request = ResourceReceipt::retain(next.recv::<Expose>().await?);
                if exposure_reply.is_some() || exposure_arguments.is_some()
                    || exposure_publication_payload.is_some() || exposure_completed.is_some() || actual_dose.is_some() || actual_profile.is_some()
                { return Err(ShellError::message("new E overlaps an unfinished actual E payload")); }
                let args = InstrumentRequest::<{ Expose::LOGICAL_LABEL }>::try_from(request.as_bytes())?;
                let mut stage = owned_stage.take().ok_or_else(|| ShellError::message("actual E has no owned Stage8"))?;
                stage.send::<SensorPermit<{ Expose::LOGICAL_LABEL }>>(&args).await?;
                let permit = owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.recv::<SensorPermit<{ Expose::LOGICAL_LABEL }>>().await?;
                let arguments = decode(request.as_bytes())?;
                let physical = effects.submit_resources([request, permit.into()])?;
                exposure_reply = Some(physical);
                exposure_arguments = Some(arguments);
                owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.send::<Loan<STAGE>>(stage).await?;
            }
            DosePassed::LOGICAL_LABEL => {
                let bytes = next.recv::<DosePassed>().await?.to_vec();
                if actual_dose.replace(bytes).is_some() { return Err(ShellError::message("duplicate actual DosePassed before Profile return")); }
            }
            DoseFailed::LOGICAL_LABEL => { next.recv::<DoseFailed>().await?; }
            label if label == Loan::<STAGE>::LOGICAL_LABEL => {
                if let Some(stage) = owned_stage.take() {
                    // Source selects the outgoing operation; this is its affine payload.
                    next.send::<Loan<STAGE>>(stage).await?;
                } else {
                    owned_stage = Some(next.recv::<Loan<STAGE>>().await?);
                    if let Some(calibration) = actual_profile.take() {
                        let completed = exposure_completed.take().ok_or_else(|| ShellError::message("Profile Stage8 return has no actual E completion"))?;
                        let dose = actual_dose.take().ok_or_else(|| ShellError::message("Profile Stage8 return has no actual DosePassed"))?;
                        if calibration["dose"]["result"] != decode(&dose)? { return Err(ShellError::message("Profile return differs from actual DosePassed")); }
                        // Same actual44->6 receive boundary as native10/15.
                        actual_exposure_data.set(Some((completed, calibration)));
                    }
                }
            }
            ProfileCompletion::LOGICAL_LABEL => {
                let bytes = next.recv::<ProfileCompletion>().await?.to_vec();
                let calibration: serde_json::Value = decode(&bytes)?;
                let completed = exposure_completed.as_ref().ok_or_else(|| ShellError::message("actual187 has no actual E completion"))?;
                let dose = actual_dose.as_ref().ok_or_else(|| ShellError::message("actual187 has no actual DosePassed"))?;
                if calibration["dose"]["result"] != decode(dose)? { return Err(ShellError::message("Stage calibration differs from actual DosePassed")); }
                validate_calibrated_exposure(&calibration, completed)?;
                let completed_bytes = encode(completed)?;
                owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.send::<ExposureCompletion>(&completed_bytes.as_slice()).await?;
                if actual_profile.replace(calibration).is_some() { return Err(ShellError::message("duplicate actual187 before Stage8 return")); }
            }
            label => return Err(owner_operation_error(label)),
        }

}

};
::core::mem::drop(dep_guest_until_exit);
let mut dep_exit_work = async {
    inlet.send::<ValidationReadClosed<DEP_VALIDATION_EXIT>>(&deposition_status).await?;
    inlet.send::<FileExit>(&deposition_status).await?;
    inlet.send::<GrownReaderClosed>(&deposition_status).await?;
    inlet.send::<AlignmentReaderClosed>(&deposition_status).await?;
    inlet.send::<Exit>(&deposition_status).await?;
    Ok::<_, ShellError>(inlet)
};
let mut finishing_work = async {
    let ((), finishing) = async {
        async {
            depositor.send::<Exit>(&deposition_status).await?;
            Ok::<(), ShellError>(())
        };
        async {
            finishing.send::<FileExit>(&deposition_status).await?;
            finishing.send::<ThicknessClosed>(&deposition_status).await?;
            if finishing.recv::<ThicknessClosed>().await? != deposition_status {
                return Err(ShellError::message("Thickness EOF differs from actual DEP Exit"));
            }
            Ok::<_, ShellError>(finishing)
        };
    }.await?;
    Ok::<_, ShellError>(finishing)
};
let mut returned_finishing = None;
loop {
    let (inlet, finishing, owner_values) = hibana_runtime::race(
        async { Ok::<_, ShellError>((Some((&mut dep_exit_work).await?), None, None)) },
        hibana_runtime::race(
            async { Ok::<_, ShellError>((None, Some((&mut finishing_work).await?), None)) },
            async { Ok::<_, ShellError>((None, None, Some(// Each Some contains an actual branch or physical reply. Losing offers are
// cancelled by the existing race before any owned Endpoint is moved.
hibana_runtime::race(
    async {
        match exposure_reply.as_mut() {
            Some(reply) => Ok::<_, ShellError>((None, None, None, None,
                Some(reply.await), None)),
            None => core::future::pending().await,
        }
    },
    hibana_runtime::race(
        async {
            match resident_stress_reply.as_mut() {
                Some(reply) => Ok::<_, ShellError>((None, None, None, None,
                    None, Some(reply.await))),
                None => core::future::pending().await,
            }
        },
        hibana_runtime::race(
            async {
                Ok::<_, ShellError>((Some(cvd_operator.offer().await?),
                    None, None, None, None, None))
            },
            hibana_runtime::race(
                async {
                    match owned_stepper.as_mut() {
                        Some(actual) => {
                            let branch = if exposure_publication_payload.is_some() {
                                actual.offer_with_send::<ExposurePublication>().await?
                            } else {
                                actual.offer_with_send::<()>().await?
                            };
                            Ok::<_, ShellError>((None, Some(branch), None,
                                None, None, None))
                        }
                        None => core::future::pending().await,
                    }
                },
                hibana_runtime::race(
                    async {
                        match owned_power.as_mut() {
                            Some(actual) => {
                                let branch = if profile_arguments.is_some() {
                                    actual.offer_with_send::<Profile>().await?
                                } else {
                                    actual.offer_with_send::<()>().await?
                                };
                                Ok::<_, ShellError>((None, None, Some(branch),
                                    None, None, None))
                            }
                            None => core::future::pending().await,
                        }
                    },
                    async {
                        match resident_work.as_mut() {
                            Some(actual) => Ok::<_, ShellError>((None, None,
                                None, Some(actual.offer().await?), None, None)),
                            None => core::future::pending().await,
                        }
                    },
                ),
            ),
        ),
    ),
).await?))) },
        ),
    ).await?;
    if let Some(actual) = inlet {
        drop(owner_values);
        returned_deposition_inlet = Some(actual);
        continue;
    }
    if let Some(actual) = finishing {
        drop(owner_values);
        returned_finishing = Some(actual);
        continue;
    }
    let (owner_branch, stepper_branch, mut power_branch, mut resident_branch,
        exposure_result, stress_result) = owner_values.ok_or_else(||
            ShellError::message("missing physical owner operation after DEP Exit"))?;
    // Literal consumer segment; HEAD_CUT is substituted at its two lexical sites.
if let Some(result) = exposure_result {
    drop((owner_branch, stepper_branch, power_branch, resident_branch));
    drop(exposure_reply.take());
    let arguments = exposure_arguments.take().ok_or_else(||
        ShellError::message("physical E reply lost its actual arguments"))?;
    let bytes = encode(&result)?;
    let completed = physical_completion(arguments, result);
    if exposure_publication_payload.replace((bytes, completed)).is_some() {
        return Err(ShellError::message("duplicate actual E publication payload"));
    }
    continue;
}
if let Some(result) = stress_result {
    drop((owner_branch, stepper_branch, power_branch, resident_branch));
    drop(resident_stress_reply.take());
    let actual = resident_work.as_mut().ok_or_else(||
        ShellError::message("Stress reply lost its actual50 Endpoint"))?;
    let bytes = encode(&result)?;
    if result["success"] == true {
        let passed = ReviewReply::from_bytes(&bytes)?;
        actual.send::<StressPassed>(&passed).await?;
        actual.send::<EtchCalibrated>(&passed).await?;
        actual.send::<StressReading>(&bytes.as_slice()).await?;
        let actual = resident_work.take().ok_or_else(||
            ShellError::message("completed Stress lost its actual50 Endpoint"))?;
        if resident_ready.replace(actual).is_some() {
            return Err(ShellError::message("duplicate completed actual50"));
        }
    } else {
        actual.send::<StressFailed>(&ReviewReply::from_bytes(&bytes)?).await?;
        actual.send::<StressReading>(&bytes.as_slice()).await?;
    }
    continue;
}
if let Some(next) = owner_branch {
    drop((stepper_branch, power_branch, resident_branch));
    if next.is::<Loan<STEPPER>>() {
        if let Some(actual) = owned_stepper.take() {
            next.send::<Loan<STEPPER>>(actual).await?;
        } else {
            owned_stepper = Some(next.recv::<Loan<STEPPER>>().await?);
        }
    } else if next.is::<Loan<STAGE>>() {
        if let Some(actual) = owned_stage.take() {
            next.send::<Loan<STAGE>>(actual).await?;
        } else {
            owned_stage = Some(next.recv::<Loan<STAGE>>().await?);
        }
    } else if next.is::<Loan<ETCH_POWER>>() {
        if let Some(actual) = owned_power.take() {
            next.send::<Loan<ETCH_POWER>>(actual).await?;
        } else {
            owned_power = Some(next.recv::<Loan<ETCH_POWER>>().await?);
        }
    } else if next.is::<Loan<DEP_INBOX>>() {
        let actual = match returned_deposition_inlet.take() {
            Some(actual) => actual,
            None => (&mut dep_exit_work).await?,
        };
        next.send::<Loan<DEP_INBOX>>(actual).await?;
    } else if next.is::<EtcherPowerClosed>() {
        next.recv::<EtcherPowerClosed>().await?;
    } else if next.is::<ReferenceChecksClosed>() {
        next.recv::<ReferenceChecksClosed>().await?;
    } else if next.is::<Loan<PATTERN_READY_FILE>>() {
        // This read-only preview selects the original source cut. Ordinary
        // typed68 send below revalidates after the head child returns.
        drop(next);
        break;
    } else {
        return Err(ShellError::message("unexpected typed physical67 operation"));
    }
    continue;
}
if power_branch.is_some() {
    let next = power_branch.take().ok_or_else(|| ShellError::message("missing actual45 branch"))?;
    drop(power_branch);
    drop((stepper_branch, resident_branch));
    if next.is::<EtchResidentTransfer>() {
        if let Some(actual) = resident_ready.take() {
            next.send::<EtchResidentTransfer>(actual).await?;
        } else {
            if resident_work.is_some() {
                return Err(ShellError::message("second actual50 while original work remains"));
            }
            resident_work = Some(next.recv::<EtchResidentTransfer>().await?);
        }
    } else if next.is::<Profile>() {
        if let Some(args) = profile_arguments.take() {
            next.send::<Profile>(&args).await?;
        } else {
            let request = next.recv::<Profile>().await?;
            let args = InstrumentRequest::<ETCH_PROFILE>::try_from(request.as_bytes())?;
            owned_power.as_mut().ok_or_else(|| ShellError::message("missing actual45"))?
                .send::<ChamberPermit<ETCH_PROFILE>>(&args).await?;
            profile_arguments = Some(args);
        }
    } else if next.is::<ProfilePassed>() {
        next.recv::<ProfilePassed>().await?;
    } else if next.is::<ProfileFailed>() {
        next.recv::<ProfileFailed>().await?;
    } else if next.is::<ReactiveEtch>() {
        let request = next.recv::<ReactiveEtch>().await?;
        let args = InstrumentRequest::<REACTIVE_ION_ETCH>::try_from(request.as_bytes())?;
        owned_power.as_mut().ok_or_else(|| ShellError::message("missing actual45"))?
            .send::<ChamberPermit<REACTIVE_ION_ETCH>>(&args).await?;
    } else if next.is::<EtchFailed>() {
        next.recv::<EtchFailed>().await?;
    } else if next.is::<EtchLoaded>() {
        next.recv::<EtchLoaded>().await?;
    } else if next.is::<OverlayReceipt>() {
        next.recv::<OverlayReceipt>().await?;
    } else if next.is::<Uniformity>() {
        let request = next.recv::<Uniformity>().await?;
        let args = InstrumentRequest::<ETCH_CHAMBER>::try_from(request.as_bytes())?;
        owned_power.as_mut().ok_or_else(|| ShellError::message("missing actual45"))?
            .send::<ChamberPermit<ETCH_CHAMBER>>(&args).await?;
    } else if next.is::<OverlayMissing>() {
        let bytes = next.recv::<OverlayMissing>().await?.to_vec();
        owned_power.as_mut().ok_or_else(|| ShellError::message("missing actual45"))?
            .send::<OverlayMissing>(&ReviewReply::from_bytes(&bytes)?).await?;
    } else if next.is::<PatternMaterialClosed>() {
        let status = next.recv::<PatternMaterialClosed>().await?;
        owned_power.as_mut().ok_or_else(|| ShellError::message("missing actual45"))?
            .send::<PatternMaterialClosed>(&status).await?;
    } else {
        return Err(ShellError::message("unexpected typed actual45 operation"));
    }
    continue;
}
if resident_branch.is_some() {
    let next = resident_branch.take().ok_or_else(|| ShellError::message("missing actual50 branch"))?;
    drop(resident_branch);
    drop(stepper_branch);
    if next.is::<MonitorRequest<ETCH_RATE>>() {
        let request = next.recv::<MonitorRequest<ETCH_RATE>>().await?;
        let args = InstrumentRequest::<ETCH_RATE>::try_from(request.as_bytes())?;
        resident_work.as_mut().ok_or_else(|| ShellError::message("missing actual50"))?
            .send::<MonitorRequest<ETCH_RATE>>(&args).await?;
    } else if next.is::<MonitorReading<ETCH_RATE>>() {
        let bytes = next.recv::<MonitorReading<ETCH_RATE>>().await?.to_vec();
        let actual = resident_work.as_mut().ok_or_else(|| ShellError::message("missing actual50"))?;
        if decode(&bytes)?["success"] == true {
            actual.send::<EtchRatePassed>(&ReviewReply::from_bytes(&bytes)?).await?;
        } else {
            actual.send::<EtchRateFailed>(&ReviewReply::from_bytes(&bytes)?).await?;
        }
    } else if next.is::<Stress>() {
        let request = ResourceReceipt::retain(next.recv::<Stress>().await?);
        let args = InstrumentRequest::<FILM_STRESS>::try_from(request.as_bytes())?;
        resident_work.as_mut().ok_or_else(|| ShellError::message("missing actual50"))?
            .send::<Stress>(&args).await?;
        if resident_stress_request.replace(request).is_some() {
            return Err(ShellError::message("duplicate retained actual Stress request"));
        }
    } else if next.is::<ChamberPermit<FILM_STRESS>>() {
        let permit = next.recv::<ChamberPermit<FILM_STRESS>>().await?;
        let request = resident_stress_request.take().ok_or_else(||
            ShellError::message("Stress permit has no actual retained request"))?;
        if resident_stress_reply.replace(effects.submit_resources([request, permit.into()])?).is_some() {
            return Err(ShellError::message("overlapping actual Stress replies"));
        }
    } else {
        return Err(ShellError::message("unexpected typed actual50 operation"));
    }
    continue;
}
let next = stepper_branch.ok_or_else(|| ShellError::message("missing physical owner selection"))?;
if next.is::<ExposurePublication>() {
    let (bytes, completed) = exposure_publication_payload.take().ok_or_else(||
        ShellError::message("actual242 has no completed physical E payload"))?;
    next.send::<ExposurePublication>(&bytes.as_slice()).await?;
    actual_exposure_publication.set(Some(completed.clone()));
    if exposure_completed.replace(completed).is_some() {
        return Err(ShellError::message("duplicate unfinished actual E completion"));
    }
} else {
            match next.label() {
            AlignmentInputClosed::LOGICAL_LABEL => {
                let status = next.recv::<AlignmentInputClosed>().await?;
                owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.send::<AlignmentInputClosed>(&status).await?;
            }
            ReadAlignment::LOGICAL_LABEL => {
                let request = next.recv::<ReadAlignment>().await?;
                let args = InstrumentRequest::<DEPOSITOR_ALIGNMENT>::try_from(request.as_bytes())?;
                owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.send::<ReadAlignment>(&args).await?;
                // The real67 offers select the original6/8 transfers.
                // Retain both actual Endpoints until the source selects them.
            }
            ValidationPublished::LOGICAL_LABEL => { next.recv::<ValidationPublished>().await?; }
            ValidationRefused::LOGICAL_LABEL => { next.recv::<ValidationRefused>().await?; }
            ReferenceValidationRefused::LOGICAL_LABEL => { next.recv::<ReferenceValidationRefused>().await?; }
            CdValidationRefused::LOGICAL_LABEL => { next.recv::<CdValidationRefused>().await?; }
            ThicknessValidationRefused::LOGICAL_LABEL => { next.recv::<ThicknessValidationRefused>().await?; }
            ReferenceClosed::LOGICAL_LABEL => {
                let status = next.recv::<ReferenceClosed>().await?;
                owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.send::<ReferenceClosed>(&status).await?;
            }
            CdClosed::LOGICAL_LABEL => {
                let status = next.recv::<CdClosed>().await?;
                owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.send::<CdClosed>(&status).await?;
            }
            ThicknessClosed::LOGICAL_LABEL => {
                let status = next.recv::<ThicknessClosed>().await?;
                owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.send::<ThicknessClosed>(&status).await?;
            }
            Exit::LOGICAL_LABEL => { exposure_status = Some(next.recv::<Exit>().await?); }
            ValidationPublicationsClosed::LOGICAL_LABEL => { next.recv::<ValidationPublicationsClosed>().await?; }
            FINAL_CD => {
                next.recv::<Dimension<FINAL_CD>>().await?;
                let stage = owned_stage.take().ok_or_else(|| ShellError::message("actual CD has no owned Stage8"))?;
                owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.send::<CdStage>(stage).await?;
            }
            THICKNESS_VERIFICATION => {
                next.recv::<Dimension<THICKNESS_VERIFICATION>>().await?;
                let stage = owned_stage.take().ok_or_else(|| ShellError::message("actual thickness has no owned Stage8"))?;
                owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.send::<ThicknessStage>(stage).await?;
            }
            ThicknessReady::LOGICAL_LABEL => { next.recv::<ThicknessReady>().await?; }
            ThicknessDenied::LOGICAL_LABEL => { next.recv::<ThicknessDenied>().await?; }
            DatumPassed::LOGICAL_LABEL => { next.recv::<DatumPassed>().await?; }
            DatumFailed::LOGICAL_LABEL => { next.recv::<DatumFailed>().await?; }
            Mount::LOGICAL_LABEL => {
                next.recv::<Mount>().await?;
                let stage = owned_stage.take().ok_or_else(|| ShellError::message("actual reference mount has no owned Stage8"))?;
                owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.send::<ReferenceStage>(stage).await?;
            }
            ReferenceMounted::LOGICAL_LABEL => { next.recv::<ReferenceMounted>().await?; }
            ReferenceDenied::LOGICAL_LABEL => { next.recv::<ReferenceDenied>().await?; }
            OverlayPassed::LOGICAL_LABEL => { next.recv::<OverlayPassed>().await?; }
            OverlayFailed::LOGICAL_LABEL => { next.recv::<OverlayFailed>().await?; }
            Expose::LOGICAL_LABEL => {
                let request = ResourceReceipt::retain(next.recv::<Expose>().await?);
                if exposure_reply.is_some() || exposure_arguments.is_some()
                    || exposure_publication_payload.is_some() || exposure_completed.is_some() || actual_dose.is_some() || actual_profile.is_some()
                { return Err(ShellError::message("new E overlaps an unfinished actual E payload")); }
                let args = InstrumentRequest::<{ Expose::LOGICAL_LABEL }>::try_from(request.as_bytes())?;
                let mut stage = owned_stage.take().ok_or_else(|| ShellError::message("actual E has no owned Stage8"))?;
                stage.send::<SensorPermit<{ Expose::LOGICAL_LABEL }>>(&args).await?;
                let permit = owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.recv::<SensorPermit<{ Expose::LOGICAL_LABEL }>>().await?;
                let arguments = decode(request.as_bytes())?;
                let physical = effects.submit_resources([request, permit.into()])?;
                exposure_reply = Some(physical);
                exposure_arguments = Some(arguments);
                owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.send::<Loan<STAGE>>(stage).await?;
            }
            DosePassed::LOGICAL_LABEL => {
                let bytes = next.recv::<DosePassed>().await?.to_vec();
                if actual_dose.replace(bytes).is_some() { return Err(ShellError::message("duplicate actual DosePassed before Profile return")); }
            }
            DoseFailed::LOGICAL_LABEL => { next.recv::<DoseFailed>().await?; }
            label if label == Loan::<STAGE>::LOGICAL_LABEL => {
                if let Some(stage) = owned_stage.take() {
                    // Source selects the outgoing operation; this is its affine payload.
                    next.send::<Loan<STAGE>>(stage).await?;
                } else {
                    owned_stage = Some(next.recv::<Loan<STAGE>>().await?);
                    if let Some(calibration) = actual_profile.take() {
                        let completed = exposure_completed.take().ok_or_else(|| ShellError::message("Profile Stage8 return has no actual E completion"))?;
                        let dose = actual_dose.take().ok_or_else(|| ShellError::message("Profile Stage8 return has no actual DosePassed"))?;
                        if calibration["dose"]["result"] != decode(&dose)? { return Err(ShellError::message("Profile return differs from actual DosePassed")); }
                        // Same actual44->6 receive boundary as native10/15.
                        actual_exposure_data.set(Some((completed, calibration)));
                    }
                }
            }
            ProfileCompletion::LOGICAL_LABEL => {
                let bytes = next.recv::<ProfileCompletion>().await?.to_vec();
                let calibration: serde_json::Value = decode(&bytes)?;
                let completed = exposure_completed.as_ref().ok_or_else(|| ShellError::message("actual187 has no actual E completion"))?;
                let dose = actual_dose.as_ref().ok_or_else(|| ShellError::message("actual187 has no actual DosePassed"))?;
                if calibration["dose"]["result"] != decode(dose)? { return Err(ShellError::message("Stage calibration differs from actual DosePassed")); }
                validate_calibrated_exposure(&calibration, completed)?;
                let completed_bytes = encode(completed)?;
                owned_stepper.as_mut().ok_or_else(|| ShellError::message("missing actual6"))?.send::<ExposureCompletion>(&completed_bytes.as_slice()).await?;
                if actual_profile.replace(calibration).is_some() { return Err(ShellError::message("duplicate actual187 before Stage8 return")); }
            }
            label => return Err(owner_operation_error(label)),
        }

}

};
let thickness_inbox = match returned_finishing.take() {
    Some(actual) => actual,
    None => (&mut finishing_work).await?,
};
::core::mem::drop(finishing_work);
::core::mem::drop(dep_exit_work);
if returned_deposition_inlet.is_some() || resident_work.is_some()
    || resident_ready.is_some() || resident_stress_request.is_some()
    || resident_stress_reply.is_some() || profile_arguments.is_some()
{
    return Err(ShellError::message("actual68 preceded retained body resources"));
}
let stepper = owned_stepper.take().ok_or_else(||
    ShellError::message("actual68 lost the real Stepper6"))?;
let power = owned_power.take().ok_or_else(||
    ShellError::message("actual68 lost the real Power45"))?;
Ok::<_, ShellError>((thickness_inbox, stepper, power, owned_stage,
    exposure_status, exposure_reply, exposure_arguments,
    exposure_publication_payload, exposure_completed, actual_dose,
    actual_profile))

            };
        }.await?;
        let (
    ((mut photo_metadata, _returned_photo_finish, pattern_closed_status),
     (cvd_metadata, _returned_dep_inbox), mut etch_metadata,
     calibration_data, mut measure_metadata, etch_measure_metadata,
     mut control_metadata, mut integration_metadata, mut reference_metadata,
     mut final_cd_metadata, mut thickness_metadata, pattern_metadata,
     (), (), (), ()),
    (),
    (final_cd_inbox, litho_inbox, mut dose_endpoint, profile_endpoint,
     pattern_ready_endpoint, pattern_check, photo_status, plasma),
    (etch_inbox, calibration_file, _etch_status),
    (mut measurer, measure_inbox, film_readout, etch_measure_endpoint, _measure_status),
    (control_inbox, _control_status),
    (reference_inbox, wafer_inbox, _integration_status),
    (operator, _returned_pattern_wafer),
    pattern_monitor,
    (),
    photo_finish_data,
) = head_values;
if pattern_closed_status != photo_status {
    return Err(ShellError::message("Returned Pattern EOF differs from actual LITHO Exit"));
}


        cvd_operator.send::<Loan<PATTERN_READY_FILE>>(pattern_ready_endpoint).await?;
            let pattern_ready_endpoint = photo_metadata.recv::<Loan<PATTERN_READY_FILE>>().await?;
    photo_metadata.send::<Loan<PATTERN_READY_FILE>>(pattern_ready_endpoint).await?;
    let pattern_ready_endpoint = measurer.recv::<Loan<PATTERN_READY_FILE>>().await?;
    measurer.send::<Loan<PATTERN_READY_FILE>>(pattern_ready_endpoint).await?;
    let returned_pattern_ready = photo_metadata.recv::<Loan<PATTERN_READY_FILE>>().await?;
    measurer.send::<Loan<MEASURE_FILE>>(measure_inbox).await?;
    let measure_inbox = cvd_operator.recv::<Loan<MEASURE_FILE>>().await?;

        let ((), (_stepper, _stage), dose_endpoint) = async {
    async {
        async {
            let [mut return_wafer, mut return_litho, mut return_profile,
                mut return_etch, mut return_control, mut return_reference,
                mut return_cd, mut return_thickness, mut return_film] = cvd_operator.par()?;
            async { return_wafer.send::<Loan<WAFER>>(wafer_inbox).await?; Ok::<(), ShellError>(()) };
            async { return_litho.send::<Loan<LITHO_INBOX>>(litho_inbox).await?; Ok::<(), ShellError>(()) };
            async { return_profile.send::<Loan<PROFILE_RESULT_FILE>>(profile_endpoint).await?; Ok::<(), ShellError>(()) };
            async { return_etch.send::<Loan<ETCH_INBOX>>(etch_inbox).await?; Ok::<(), ShellError>(()) };
            async { return_control.send::<Loan<CONTROL_FILE>>(control_inbox).await?; Ok::<(), ShellError>(()) };
            async { return_reference.send::<Loan<REFERENCE_FILE>>(reference_inbox).await?; Ok::<(), ShellError>(()) };
            async { return_cd.send::<Loan<FINAL_CD_FILE>>(final_cd_inbox).await?; Ok::<(), ShellError>(()) };
            async { return_thickness.send::<Loan<THICKNESS_FILE>>(thickness_inbox).await?; Ok::<(), ShellError>(()) };
            async { return_film.send::<Loan<FILM_MEASURE_FILE>>(film_readout).await?; Ok::<(), ShellError>(()) };
            Ok::<(), ShellError>(())
        };
        async {
            // Both existing11 receive rows progress independently. Waiting
            // for190 before receiving70 would recreate a real source cycle.
            let [mut returned_litho, mut returned_profile] = photo_metadata.par()?;
            async {
                let mut actual = returned_litho.recv::<Loan<LITHO_INBOX>>().await?;
                if actual.recv::<ExposureResultClosed>().await? != photo_status {
                    return Err(ShellError::message("Exposed EOF differs from actual LITHO Exit"));
                }
                Ok::<(), ShellError>(())
            };
            async {
                let mut actual = returned_profile.recv::<Loan<PROFILE_RESULT_FILE>>().await?;
                if actual.recv::<ProfileResultClosed>().await? != photo_status {
                    return Err(ShellError::message("Profile EOF differs from actual LITHO Exit"));
                }
                Ok::<(), ShellError>(())
            };
            Ok::<(), ShellError>(())
        };
        async { let _actual = integration_metadata.recv::<Loan<WAFER>>().await?; Ok::<(), ShellError>(()) };
        async { let _actual = etch_metadata.recv::<Loan<ETCH_INBOX>>().await?; Ok::<(), ShellError>(()) };
        async { let _actual = control_metadata.recv::<Loan<CONTROL_FILE>>().await?; Ok::<(), ShellError>(()) };
        async { let _actual = reference_metadata.recv::<Loan<REFERENCE_FILE>>().await?; Ok::<(), ShellError>(()) };
        async { let _actual = final_cd_metadata.recv::<Loan<FINAL_CD_FILE>>().await?; Ok::<(), ShellError>(()) };
        async { let _actual = thickness_metadata.recv::<Loan<THICKNESS_FILE>>().await?; Ok::<(), ShellError>(()) };
        async { let _actual = measure_metadata.recv::<Loan<FILM_MEASURE_FILE>>().await?; Ok::<(), ShellError>(()) };
        Ok::<(), ShellError>(())
    };
async {
    let next = stepper.offer_with_send::<ExposureResultClosed>().await?;
    if !next.is::<ExposureResultClosed>() {
        return Err(ShellError::message("remaining Stepper operation before actual190"));
    }
    let status = exposure_status.ok_or_else(||
        ShellError::message("actual190 has no received Litho status"))?;
    if exposure_reply.is_some() || exposure_arguments.is_some()
        || exposure_publication_payload.is_some() || exposure_completed.is_some()
        || actual_dose.is_some() || actual_profile.is_some() || owned_stage.is_none()
    {
        return Err(ShellError::message("actual190 precedes retained E data or Stage8 return"));
    }
    next.send::<ExposureResultClosed>(&status).await?;
    stepper.send::<Exit>(&status).await?;
    let stage = owned_stage.take().ok_or_else(||
        ShellError::message("terminal Stepper lacks actual Stage8"))?;
    Ok::<_, ShellError>((stepper, stage))
};
    async {
        if dose_endpoint.recv::<DoseResultClosed>().await? != photo_status {
            return Err(ShellError::message("Dose EOF differs from actual LITHO Exit"));
        }
        Ok::<_, ShellError>(dose_endpoint)
    };
}.await?;

        Ok::<_, ShellError>((photo_metadata, cvd_metadata, etch_metadata,
        calibration_data, measure_metadata, etch_measure_metadata,
        control_metadata, integration_metadata, reference_metadata,
        final_cd_metadata, thickness_metadata, pattern_metadata,
        measurer, operator, pattern_monitor, photo_finish_data, plasma,
        calibration_file, measure_inbox, etch_measure_endpoint, dose_endpoint, power, pattern_check,
        (_returned_photo_finish, _returned_dep_inbox, _returned_pattern_wafer,
            returned_pattern_ready)))
    };
}.await?;

            cvd_operator
                .send::<Loan<ETCH_CALIBRATION_FILE>>(calibration_file)
                .await?;
            let _returned_calibration = calibration_data
                .recv::<Loan<ETCH_CALIBRATION_FILE>>()
                .await?;
            cvd_operator
                .send::<Loan<MEASURE_FILE>>(measure_inbox)
                .await?;
            let _returned_measure = measure_metadata.recv::<Loan<MEASURE_FILE>>().await?;
            cvd_operator
                .send::<Loan<ETCH_MEASURE_FILE>>(etch_measure_endpoint)
                .await?;
            let _returned_etch_measure = etch_measure_metadata
                .recv::<Loan<ETCH_MEASURE_FILE>>()
                .await?;

            // The same65 already returned43->11 before its actual public241.
            cvd_operator
                .send::<Loan<DOSE_RESULT_FILE>>(dose_endpoint)
                .await?;
            let _returned_dose_file = photo_metadata.recv::<Loan<DOSE_RESULT_FILE>>().await?;

            // The same14 already returned67->15 at its own actual EOF boundary.

            cvd_operator
                .send::<Loan<PATTERN_CHECK>>(pattern_check)
                .await?;
            let _returned_pattern_check = pattern_metadata.recv::<Loan<PATTERN_CHECK>>().await?;

            let actual_probe_return = cvd_operator.offer().await?;
            Ok::<_, ShellError>((
                actual_probe_return,
                late_values,
                (
                    photo_metadata,
                    cvd_metadata,
                    measurer,
                    operator,
                    pattern_monitor,
                    photo_finish_data,
                    plasma,
                    power,
                    (
                        etch_metadata,
                        calibration_data,
                        measure_metadata,
                        etch_measure_metadata,
                        control_metadata,
                        integration_metadata,
                        reference_metadata,
                        final_cd_metadata,
                        thickness_metadata,
                        pattern_metadata,
                    ),
                    returned_head_resources,
                    (
                        _returned_calibration,
                        _returned_measure,
                        _returned_etch_measure,
                        _returned_dose_file,
                        _returned_pattern_check,
                    ),
                ),
            ))
        };

        // The runtime owns these three complete futures. The same real67 source cut
        // ends main_work; losing idle service futures are then dropped in place by the
        // existing race. Actual physical Replies and Probe35 stay in their outer slots.
        let (
            actual_probe_return,
            late_values,
            (
                mut photo_metadata,
                mut cvd_metadata,
                mut measurer,
                mut operator,
                pattern_monitor,
                photo_finish_data,
                plasma,
                mut power,
                _returned_metadata,
                _returned_head_resources,
                _returned_body_resources,
            ),
        ) = hibana_runtime::race(main_work, async {
            hibana_runtime::race(cvd_service, met_service).await?;
            Err(ShellError::message(
                "a shared service ended before its original terminal cut",
            ))
        })
        .await?;

        let (
            mut dose_monitor,
            (rie, etcher),
            monitor_input,
            (mut sensor, _returned_meter),
            exposure_result_data,
            dose_result_data,
            profile_result_data,
            grown_data,
            alignment_data,
            film_growth_data,
            film_result_data,
        ) = late_values;

        if cvd_growth_reply.is_some()
            || cvd_rate_request.is_some()
            || cvd_rate_reply.is_some()
            || cvd_rate_result.is_some()
            || cvd_integrity_reply.is_some()
        {
            return Err(ShellError::message(
                "owner terminal admitted while an original physical reply was still held",
            ));
        }
        let rate_probe = cvd_probe.take().ok_or_else(|| {
            ShellError::message("owner terminal did not retain the actual Probe35")
        })?;
        actual_probe_return.send::<Loan<PROBE>>(rate_probe).await?;

        let ((), rie) = async {
            async {
                let _returned_probe = sensor.recv::<Loan<PROBE>>().await?;
                sensor.send::<Loan<MONITOR>>(pattern_monitor).await?;
                let _returned_pattern_monitor = photo_metadata.recv::<Loan<MONITOR>>().await?;
                cvd_operator.send::<Loan<RIE>>(rie).await?;
                Ok::<(), ShellError>(())
            };
            async { Ok::<_, ShellError>(power.recv::<Loan<RIE>>().await?) };
        }
        .await?;

        // This actual44 receive precedes retirement of the separate real66 view.
        cvd_operator
            .send::<Loan<PHOTO_FINISH_DATA>>(photo_finish_data)
            .await?;
        let _returned_photo_data = photo_metadata.recv::<Loan<PHOTO_FINISH_DATA>>().await?;
        cvd_operator.send::<Loan<RIE>>(rie).await?;
        let _returned_rie = operator.recv::<Loan<RIE>>().await?;
        cvd_operator
            .send::<Loan<MONITOR_INPUT>>(monitor_input)
            .await?;
        let _returned_monitor_input = sensor.recv::<Loan<MONITOR_INPUT>>().await?;

        cvd_operator.send::<Loan<GROWN_DATA>>(grown_data).await?;
        let _returned_grown_data = photo_metadata.recv::<Loan<GROWN_DATA>>().await?;
        dose_monitor
            .send::<Loan<ALIGNMENT_DATA>>(alignment_data)
            .await?;
        let _returned_alignment_data = photo_metadata.recv::<Loan<ALIGNMENT_DATA>>().await?;
        cvd_operator
            .send::<Loan<EXPOSURE_RESULT_DATA>>(exposure_result_data)
            .await?;
        let _returned_exposure_data = photo_metadata.recv::<Loan<EXPOSURE_RESULT_DATA>>().await?;
        metrology
            .send::<Loan<FILM_GROWTH_DATA>>(film_growth_data)
            .await?;
        let _returned_film_growth = photo_metadata.recv::<Loan<FILM_GROWTH_DATA>>().await?;
        metrology
            .send::<Loan<FILM_RESULT_DATA>>(film_result_data)
            .await?;
        let _returned_film_result = photo_metadata.recv::<Loan<FILM_RESULT_DATA>>().await?;
        metrology
            .send::<Loan<FILM_RESULT_PRODUCER>>(film_result_producer)
            .await?;
        let _returned_film_producer = photo_metadata.recv::<Loan<FILM_RESULT_PRODUCER>>().await?;
        cvd_operator
            .send::<Loan<DOSE_RESULT_DATA>>(dose_result_data)
            .await?;
        let _returned_dose_data = photo_metadata.recv::<Loan<DOSE_RESULT_DATA>>().await?;
        cvd_operator
            .send::<Loan<PROFILE_RESULT_DATA>>(profile_result_data)
            .await?;
        let _returned_profile_data = photo_metadata.recv::<Loan<PROFILE_RESULT_DATA>>().await?;

        cvd_operator.send::<Loan<CVD_STAGE>>(cvd_stage).await?;
        let _returned_cvd = cvd_metadata.recv::<Loan<CVD_STAGE>>().await?;
        cvd_operator.send::<Loan<METROLOGY>>(metrology).await?;
        let returned_metrology = measurer.recv::<Loan<METROLOGY>>().await?;
        drop(returned_metrology);
        fab_files.send::<Loan<DOSE_MONITOR>>(dose_monitor).await?;
        let _returned_dose_monitor = photo_metadata.recv::<Loan<DOSE_MONITOR>>().await?;
        cvd_operator.send::<Loan<PLASMA_INPUT>>(plasma).await?;
        let _returned_plasma = operator.recv::<Loan<PLASMA_INPUT>>().await?;
        cvd_operator.send::<Loan<ETCH_POWER>>(power).await?;
        let _returned_power = operator.recv::<Loan<ETCH_POWER>>().await?;
        cvd_operator.send::<Loan<ETCH_RESIDENT>>(etcher).await?;
        let _returned_etcher = operator.recv::<Loan<ETCH_RESIDENT>>().await?;
        Ok::<(), ShellError>(())
    };
    let result = hibana_runtime::race(all_work, io.run(bus)).await;
    bus.checkpoint(SESSION, tap.checkpoint());
    io.finish(
        bus,
        result,
        Some("15M pattern fabrication, CVD growth, metrology and reporting"),
    )
    .await
}

#[cfg(test)]
#[test]
fn calibration_instrument_handoffs_project() {
    assert_eq!(g::diagnose(&source()), None);
}

#[cfg(test)]
#[path = "medium/finishing.rs"]
mod finishing;
