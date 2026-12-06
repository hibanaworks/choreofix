//! Cross-calibrated wafer fabrication in 15M.
use super::{
    ALIGNER, ALL_VALIDATED, CONFIRM_DEP, CONFIRM_ETCH, CONFIRM_LITHO, Confirmation, ENGINEER,
    TERMINAL, WAFER,
};
use super::{
    CD, CONTROL, CONTROL_FILE, CONTROL_FILES, CONTROL_TERM, ChamberPermit, Dimension, DoseFailed,
    DosePassed, ETCH_ENDPOINT, ETCH_OPERATOR, ETCH_POWER, ETCH_PROFILE, EXPOSURE_DOSE,
    EndpointFailed, EndpointPassed, Expose, Exposed, FabReady, InstrumentRequest, LITHO,
    LITHO_FILES, LITHO_INBOX, LITHO_TERM, MEASURE_FILE, MEASURE_FILES, MEASURE_TERM, MEASURER,
    METROLOGY, MONITOR, MonitorReading, MonitorRequest, PATTERN_ETCH, PATTERN_WAFER, PLASMA_INPUT,
    PROFILE, PatternEtch, PatternFailed, PatternLoaded, PatternResult, RIE, Reading, STAGE,
    STEPPER, THICKNESS, recipient_io,
};
use super::{
    CVD_STAGE, DEP, DEP_FILES, DEP_INBOX, DEP_TERM, DEPOSITION_RATE, DEPOSITOR_ALIGNMENT, Grown,
    Growth, METER, MONITOR_INPUT, PROBE, Rate, RateFailed, RatePassed, RateResult, SENSOR,
    SampleResult, SensorPermit,
};
use super::{CrossReference, CrossReferenceFailed, CrossReferenceResult};
use super::{
    ETCH, ETCH_FILES, ETCH_INBOX, ETCH_RATE, ETCH_TERM, EtchFailed, EtchRateFailed, EtchRatePassed,
    EtchResult, FILM_STRESS, REACTIVE_ION_ETCH, ReactiveEtch,
};
use super::{ETCH_CHAMBER, FILM_INTEGRITY, FilmResult, Uniformity, UniformityResult};
use super::{FINAL_CD, Measure, Measured, Mount, Mounted, OverlayFailed, OverlayPassed};
use super::{REFERENCE_DATUM, THICKNESS_VERIFICATION};
use choreofix::{
    imp::{
        json::{decode, encode},
        projection::rows,
    },
    shell::{
        GUEST_MEMORY_BYTES, ShellError, ShellResult,
        global::{Exit, FileExit, Loan, file_metadata, private_io},
        imp::{
            bus::Bus,
            private_fs::PrivateFs,
            review_reply::ReviewReply,
            service::{ReceivedEffects, ResourceEffects, ResourceReceipt},
        },
        localside,
    },
};
use hibana::{
    g::{self, Message},
    runtime::{
        SessionKitStorage,
        ids::SessionId,
        program::{Projectable, project},
    },
};
use hibana_wasip1_runtime::{
    ChoreoFsFile, ChoreoFsFiles, GuestMemory, HibanaWasiGuestStorage,
    choreofs::{ChoreoFsObject, FdSpec, ObjectId},
    protocol::{FdBinding, FdReadRow, FdWriteRow},
};
use serde_json::json;

type Profile = g::Msg<ETCH_PROFILE, InstrumentRequest<ETCH_PROFILE>>;
type ProfileReading<'a> = g::Msg<93, &'a [u8]>;
type ProfilePassed<'a> = g::Msg<94, ReviewReply<'a, true>>;
type ProfileFailed<'a> = g::Msg<95, ReviewReply<'a, false>>;
type RequestReport = g::Msg<97, InstrumentRequest<CD>>;
type PatternReport<'a> = g::Msg<98, &'a [u8]>;
type ClearedPattern<'a> = g::Msg<99, ReviewReply<'a, true>>;
type ReleasePattern = g::Msg<100, InstrumentRequest<ETCH_ENDPOINT>>;
type MountedWafer<'a, const ROLE: u8> = g::Msg<96, hibana::Endpoint<'a, ROLE>>;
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
const REFERENCE_FILE: u8 = 56;
const FINAL_CD_FILE: u8 = 57;
const THICKNESS_FILE: u8 = 58;
const REFERENCE_FILE_DATA: u8 = 59;
const FINAL_CD_FILE_DATA: u8 = 60;
const THICKNESS_FILE_DATA: u8 = 61;
const ETCH_CALIBRATION_FILE: u8 = 62;
const ETCH_CALIBRATION_DATA: u8 = 63;
const PUBLISHER: u8 = 64;
const FAB_FILES: u8 = 49;
const ETCH_RESIDENT: u8 = 50;
const ETCH_MEASURE_FILE: u8 = 51;
const ETCH_MEASURE_FILES: u8 = 52;
const DOSE_MONITOR: u8 = 53;
const PATTERN_CHECK: u8 = 54;
const PATTERN_FILES: u8 = 55;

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

fn source() -> impl Projectable {
    let dose = g::seq(
        g::send::<LITHO_INBOX, STAGE, MonitorRequest<EXPOSURE_DOSE>>(),
        g::seq(
            g::send::<STAGE, MONITOR_INPUT, MonitorRequest<EXPOSURE_DOSE>>(),
            g::send::<MONITOR_INPUT, STAGE, MonitorReading<EXPOSURE_DOSE>>(),
        ),
    );
    let read_dose = g::send::<MONITOR_INPUT, LITHO_INBOX, MonitorReading<EXPOSURE_DOSE>>();
    let passed_dose = g::seq(
        g::send::<STAGE, MONITOR_INPUT, DosePassed>(),
        g::seq(g::send::<DOSE_MONITOR, RIE, Loan<STAGE>>(), read_dose),
    );
    let failed_dose = g::seq(
        g::send::<STAGE, MONITOR_INPUT, DoseFailed>(),
        g::seq(read_dose, dose),
    );
    let profile = g::seq(
        g::send::<LITHO_INBOX, STAGE, Profile>(),
        g::seq(
            g::send::<RIE, ETCH_POWER, Profile>(),
            g::send::<ETCH_POWER, RIE, ChamberPermit<ETCH_PROFILE>>(),
        ),
    );
    let read_profile = g::send::<RIE, LITHO_INBOX, ProfileReading>();
    let passed_profile = g::seq(
        g::send::<RIE, STAGE, ProfilePassed>(),
        g::seq(
            g::send::<RIE, ETCH_POWER, ProfilePassed>(),
            g::seq(g::send::<RIE, STEPPER, Loan<STAGE>>(), read_profile),
        ),
    );
    let failed_profile = g::seq(
        g::send::<RIE, STAGE, ProfileFailed>(),
        g::seq(
            g::send::<RIE, ETCH_POWER, ProfileFailed>(),
            g::seq(read_profile, profile),
        ),
    );
    let exposure_permit = g::send::<STAGE, STEPPER, SensorPermit<{ Expose::LOGICAL_LABEL }>>();
    let alignment_permit = g::send::<STAGE, STEPPER, SensorPermit<DEPOSITOR_ALIGNMENT>>();
    let exposure_request = g::send::<LITHO_INBOX, STEPPER, Expose>();
    let exposure_mount = g::seq(
        exposure_permit,
        g::send::<STEPPER, DOSE_MONITOR, Loan<STAGE>>(),
    );
    let exposure_result = g::send::<STEPPER, LITHO_INBOX, Exposed>();
    let dose = g::seq(
        dose,
        g::route(passed_dose, g::seq(failed_dose.roll(), passed_dose)),
    );
    let profile = g::seq(
        profile,
        g::route(
            passed_profile,
            g::seq(failed_profile.roll(), passed_profile),
        ),
    );
    let exposure_calibration = g::seq(dose, profile);
    let exposure = g::seq(
        g::seq(exposure_request, exposure_mount),
        g::par(exposure_result, exposure_calibration),
    );
    let pattern = g::seq(
        g::send::<LITHO_INBOX, RIE, PatternEtch>(),
        g::seq(
            g::send::<RIE, PLASMA_INPUT, PatternEtch>(),
            g::seq(
                g::send::<RIE, ETCH_POWER, PatternEtch>(),
                g::send::<ETCH_POWER, RIE, ChamberPermit<PATTERN_ETCH>>(),
            ),
        ),
    );
    let read_pattern = g::send::<PLASMA_INPUT, LITHO_INBOX, PatternResult>();
    let loaded = g::seq(
        g::send::<PLASMA_INPUT, PATTERN_WAFER, PatternLoaded>(),
        g::seq(
            g::send::<ETCH_OPERATOR, ETCH_POWER, MountedWafer<PATTERN_WAFER>>(),
            g::seq(
                g::send::<ETCH_POWER, MONITOR, MountedWafer<PATTERN_WAFER>>(),
                read_pattern,
            ),
        ),
    );
    let retry = g::seq(
        g::send::<PLASMA_INPUT, PATTERN_WAFER, PatternFailed>(),
        g::seq(
            g::send::<RIE, ETCH_POWER, PatternFailed>(),
            g::seq(read_pattern, pattern),
        ),
    );
    let inspect = g::seq(
        g::send::<PATTERN_CHECK, PATTERN_WAFER, MonitorRequest<ETCH_ENDPOINT>>(),
        g::seq(
            g::send::<PATTERN_WAFER, MONITOR_INPUT, MonitorRequest<ETCH_ENDPOINT>>(),
            g::send::<MONITOR_INPUT, PATTERN_WAFER, MonitorReading<ETCH_ENDPOINT>>(),
        ),
    );
    let reading = g::send::<MONITOR_INPUT, PATTERN_CHECK, MonitorReading<ETCH_ENDPOINT>>();
    let cleared = g::seq(
        g::send::<PATTERN_WAFER, MONITOR_INPUT, EndpointPassed>(),
        g::seq(
            g::send::<MONITOR, ETCH_POWER, MountedWafer<PATTERN_WAFER>>(),
            g::par(
                g::send::<ETCH_POWER, ETCH_OPERATOR, MountedWafer<PATTERN_WAFER>>(),
                reading,
            ),
        ),
    );
    let recheck = g::seq(
        g::send::<PATTERN_WAFER, MONITOR_INPUT, EndpointFailed>(),
        g::seq(reading, inspect),
    );
    let measurement = g::seq(
        g::send::<MEASURE_FILE, METROLOGY, Dimension<CD>>(),
        g::send::<METROLOGY, MEASURE_FILE, Reading<CD>>(),
    );
    let report = g::seq(
        g::send::<MEASURE_FILE, METROLOGY, RequestReport>(),
        g::send::<METROLOGY, CONTROL_FILE, PatternReport>(),
    );
    let measured = g::seq(
        g::send::<LITHO_INBOX, METROLOGY, ReleasePattern>(),
        g::seq(
            g::send::<METROLOGY, MEASURE_FILE, FabReady<LITHO_INBOX>>(),
            g::seq(measurement.roll(), report.roll()),
        ),
    );
    let pattern_and_inspection = g::seq(
        g::seq(pattern, g::route(loaded, g::seq(retry.roll(), loaded))),
        g::seq(
            g::seq(inspect, g::route(cleared, g::seq(recheck.roll(), cleared))),
            g::send::<MONITOR, METROLOGY, ClearedPattern>(),
        ),
    );
    let finish_fabrication = g::seq(pattern_and_inspection.roll(), measured);
    let expose_then_finish = g::seq(exposure.roll(), finish_fabrication);
    let fabrication_without_deposition = expose_then_finish.roll();
    let load_etch = g::seq(
        g::send::<ETCH_INBOX, RIE, ReactiveEtch>(),
        g::seq(
            g::send::<RIE, ETCH_POWER, ReactiveEtch>(),
            g::send::<ETCH_POWER, RIE, ChamberPermit<REACTIVE_ION_ETCH>>(),
        ),
    );
    let etch_reply = g::send::<ETCH_RESIDENT, ETCH_INBOX, EtchResult>();
    let loaded_etch = g::seq(
        etch_reply,
        g::send::<RIE, ETCH_POWER, MountedWafer<ETCH_RESIDENT>>(),
    );
    let retry_etch = g::seq(
        g::send::<RIE, ETCH_POWER, EtchFailed>(),
        g::seq(etch_reply, load_etch),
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
            g::send::<ETCH_POWER, RIE, MountedWafer<ETCH_RESIDENT>>(),
        ),
    );
    let retry_stress = g::seq(
        g::send::<ETCH_RESIDENT, CVD_STAGE, StressFailed>(),
        g::seq(stress_reply, stress),
    );
    let etcher_closed = g::seq(
        g::send::<ETCH_INBOX, RIE, EtcherClosed>(),
        g::par(
            g::par(
                g::send::<RIE, CVD_STAGE, EtcherStressClosed>(),
                g::send::<RIE, ETCH_CALIBRATION_FILE, EtcherClosed>(),
            ),
            g::par(
                g::send::<RIE, MONITOR_INPUT, EtcherMonitoringClosed>(),
                g::par(
                    g::send::<RIE, ETCH_POWER, EtcherPowerClosed>(),
                    g::seq(
                        g::send::<RIE, METROLOGY, EtchReleaseClosed>(),
                        g::send::<METROLOGY, ETCH_MEASURE_FILE, EtchNoticeClosed>(),
                    ),
                ),
            ),
        ),
    );
    let etch_mount = g::seq(
        load_etch,
        g::route(loaded_etch, g::seq(retry_etch.roll(), loaded_etch)),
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
    let reactive_etch = g::seq(etch_mount, etch_calibration);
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
    let etch_ready = g::seq(
        g::send::<ETCH_INBOX, METROLOGY, ReleaseEtch>(),
        g::seq(
            g::send::<METROLOGY, ETCH_MEASURE_FILE, EtchNotice>(),
            g::par(measure_etch, etcher_closed),
        ),
    );
    let etch_not_released = g::seq(etcher_closed, measurement_closed);
    let etcher = g::route(
        g::seq(
            reactive_etch.roll(),
            g::route(etch_ready, etch_not_released),
        ),
        etch_not_released,
    );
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
    let file_exit = g::send::<DEP_INBOX, DEP_FILES, FileExit>();
    let metadata = g::route(
        g::seq(file_metadata::<DEP_INBOX, DEP_FILES>().roll(), file_exit),
        file_exit,
    );
    let sample = g::seq(
        g::send::<DEP_INBOX, CVD_STAGE, Rate>(),
        g::seq(
            g::send::<PROBE, MONITOR_INPUT, Rate>(),
            g::send::<MONITOR_INPUT, PROBE, SensorPermit<DEPOSITION_RATE>>(),
        ),
    );
    let read_rate = g::send::<CVD_STAGE, DEP_INBOX, RateResult>();
    let passed_rate = g::seq(g::send::<PROBE, MONITOR_INPUT, RatePassed>(), read_rate);
    let failed_rate = g::seq(g::send::<PROBE, MONITOR_INPUT, RateFailed>(), read_rate);
    let alignment_request = g::seq(
        g::send::<DEP_INBOX, CVD_STAGE, ReadAlignment>(),
        g::send::<CVD_STAGE, STEPPER, ReadAlignment>(),
    );
    let alignment_reading = g::send::<CVD_STAGE, DEP_INBOX, AlignmentReading>();
    let retry_rate = g::seq(failed_rate, sample);
    let stable_rate = g::seq(
        sample,
        g::route(passed_rate, g::seq(retry_rate.roll(), passed_rate)),
    );
    let exit = g::send::<DEP_INBOX, CVD_STAGE, Exit>();
    let released = g::send::<PROBE, MONITOR_INPUT, FileExit>();
    let film = g::send::<METROLOGY, MEASURE_FILE, FilmNotice>();
    let film_closed = g::send::<CVD_STAGE, MEASURE_FILE, FilmClosed>();
    let film_done = g::send::<MEASURE_FILE, METROLOGY, FilmDone>();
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
            g::par(
                fabrication_notices::<DEP_INBOX, CONFIRM_DEP>(
                    g::seq(
                        g::send::<DEP_INBOX, METROLOGY, ReadDisposition<DEP_DISPOSITION>>(),
                        g::send::<METROLOGY, DEP_INBOX, LotDisposition<DEP_DISPOSITION>>(),
                    ),
                    g::send::<DEP_INBOX, METROLOGY, ValidationReadClosed<DEP_VALIDATION_EXIT>>(),
                ),
                fabrication_notices::<ETCH_INBOX, CONFIRM_ETCH>(
                    g::seq(
                        g::send::<ETCH_INBOX, METROLOGY, ReadDisposition<ETCH_DISPOSITION>>(),
                        g::send::<METROLOGY, ETCH_INBOX, LotDisposition<ETCH_DISPOSITION>>(),
                    ),
                    g::send::<ETCH_INBOX, METROLOGY, ValidationReadClosed<ETCH_VALIDATION_EXIT>>(),
                ),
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
    let reference_attempt = g::seq(
        g::send::<REFERENCE_FILE, METROLOGY, Mount>(),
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
    let close_reference_checks = g::seq(
        g::seq(
            g::send::<WAFER, METROLOGY, ReferenceChecksClosed>(),
            g::send::<WAFER, CVD_STAGE, ReferenceChecksClosed>(),
        ),
        g::seq(
            g::send::<WAFER, RIE, ReferenceChecksClosed>(),
            g::send::<RIE, ETCH_POWER, ReferenceChecksClosed>(),
        ),
    );
    let film_integrity = g::seq(
        g::send::<WAFER, CVD_STAGE, FilmIntegrity>(),
        g::seq(
            g::send::<CVD_STAGE, METROLOGY, FilmIntegrity>(),
            g::seq(
                g::route(
                    g::seq(
                        g::send::<METROLOGY, CVD_STAGE, OverlayReceipt>(),
                        g::send::<METROLOGY, CVD_STAGE, FilmIntegrity>(),
                    ),
                    g::send::<METROLOGY, CVD_STAGE, OverlayMissing>(),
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
    let final_cd = g::seq(
        g::send::<FINAL_CD_FILE, METROLOGY, Dimension<FINAL_CD>>(),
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
    let thickness_stage = g::seq(
        g::send::<THICKNESS_FILE, METROLOGY, Dimension<THICKNESS_VERIFICATION>>(),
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
    let stage_requests = g::route(
        g::route(reference_attempt, g::route(final_cd, thickness_stage)),
        g::route(overlay_closed, g::route(cd_closed, thickness_closed)),
    )
    .roll();
    let publish = g::send::<CONTROL_FILE, METROLOGY, Confirmation<ALL_VALIDATED>>();
    let publication_result = g::send::<METROLOGY, CONTROL_FILE, PublicationResult>();
    let published = g::send::<METROLOGY, PUBLISHER, ValidationPublished>();
    let refused = g::send::<METROLOGY, PUBLISHER, ValidationRefused>();
    let update = g::seq(
        publish,
        g::seq(g::route(published, refused), publication_result),
    );
    let authorization = g::seq(
        published,
        g::par(
            g::seq(
                g::send::<PUBLISHER, STEPPER, ValidationPublished>(),
                stage_requests,
            ),
            g::seq(
                publication_result,
                g::route(g::seq(update.roll(), finish_validation), finish_validation),
            ),
        ),
    );
    let decline = g::seq(
        refused,
        g::par(
            g::send::<PUBLISHER, STEPPER, ValidationRefused>(),
            publication_result,
        ),
    );
    let withdraw = g::seq(
        finish_validation,
        g::seq(
            g::send::<PUBLISHER, STEPPER, ValidationPublicationsClosed>(),
            g::par(overlay_closed, g::par(cd_closed, thickness_closed)),
        ),
    );
    let attempt = g::route(g::seq(publish, g::route(authorization, decline)), withdraw);
    let reference_checks = g::route(
        g::route(
            g::seq(
                film_integrity.roll(),
                g::route(
                    g::seq(etch_uniformity.roll(), close_reference_checks),
                    close_reference_checks,
                ),
            ),
            g::seq(
                etch_uniformity.roll(),
                g::route(
                    g::seq(film_integrity.roll(), close_reference_checks),
                    close_reference_checks,
                ),
            ),
        ),
        close_reference_checks,
    );
    let close = g::seq(
        exit,
        g::par(
            g::seq(
                g::send::<CVD_STAGE, METROLOGY, FilmClosed>(),
                g::seq(film, g::par(film_done, film_closed)),
            ),
            g::par(g::send::<CVD_STAGE, STEPPER, Exit>(), released),
        ),
    );
    let close_after_alignment = g::seq(
        exit,
        g::par(
            g::seq(
                g::send::<CVD_STAGE, METROLOGY, FilmClosed>(),
                g::seq(film, g::par(film_done, film_closed)),
            ),
            released,
        ),
    );
    let film_measurement = g::seq(
        g::send::<MEASURE_FILE, METROLOGY, Dimension<THICKNESS>>(),
        g::send::<METROLOGY, MEASURE_FILE, Reading<THICKNESS>>(),
    );
    let film_report = g::send::<MEASURE_FILE, METROLOGY, RequestFilmReport>().roll();
    let film_measurements = g::route(
        g::seq(
            film_measurement.roll(),
            g::route(g::seq(film_report, film_done), film_done),
        ),
        film_done,
    );
    let film_ready = g::seq(
        g::send::<DEP_INBOX, CVD_STAGE, ReleaseFilm>(),
        g::seq(
            g::seq(g::send::<CVD_STAGE, METROLOGY, AlignmentPassed>(), film),
            g::par(
                film_measurements,
                g::seq(exit, g::par(film_closed, released)),
            ),
        ),
    );
    let passed_alignment = g::seq(
        g::send::<STEPPER, CVD_STAGE, AlignmentPassed>(),
        alignment_reading,
    );
    let failed_alignment = g::seq(
        g::send::<STEPPER, CVD_STAGE, AlignmentFailed>(),
        g::send::<STEPPER, DEP_INBOX, AlignmentReading>(),
    );
    let request_alignment = g::seq(alignment_request, alignment_permit);
    let film_or_close = g::route(film_ready, close_after_alignment);
    let alignment = g::seq(
        request_alignment,
        g::route(
            g::seq(passed_alignment, film_or_close),
            g::seq(failed_alignment, close_after_alignment),
        ),
    );
    let alignment_or_close = g::route(alignment, close);
    let aligned_then_expose = g::seq(
        request_alignment,
        g::route(
            g::seq(passed_alignment, g::par(film_or_close, expose_then_finish)),
            g::seq(
                failed_alignment,
                g::par(close_after_alignment, expose_then_finish),
            ),
        ),
    );
    let closed_then_expose = g::seq(close, fabrication_without_deposition);
    let exposure_finished = g::par(finish_fabrication, alignment_or_close);
    let rate_before_alignment = g::route(g::seq(stable_rate.roll(), alignment_or_close), close);
    let rate_then_choose_stage = g::seq(
        stable_rate.roll(),
        g::route(
            aligned_then_expose,
            g::route(
                g::seq(exposure.roll(), exposure_finished),
                closed_then_expose,
            ),
        ),
    );

    let growth_request = g::send::<DEP_INBOX, CVD_STAGE, Growth>();
    let growth_result = g::send::<CVD_STAGE, DEP_INBOX, Grown>();
    let growth_first = g::seq(
        growth_request,
        g::par(
            growth_result,
            g::route(
                rate_then_choose_stage,
                g::route(
                    g::seq(
                        g::seq(exposure_request, exposure_mount),
                        g::par(
                            exposure_result,
                            g::seq(
                                g::par(stable_rate.roll(), exposure_calibration),
                                exposure_finished,
                            ),
                        ),
                    ),
                    closed_then_expose,
                ),
            ),
        ),
    );

    let growth_during_dose = g::seq(
        growth_request,
        g::par(
            growth_result,
            g::seq(
                g::par(exposure_calibration, stable_rate.roll()),
                exposure_finished,
            ),
        ),
    );
    let growth_during_profile = g::seq(
        growth_request,
        g::par(
            growth_result,
            g::seq(g::par(profile, stable_rate.roll()), exposure_finished),
        ),
    );
    let growth_after_calibration =
        g::seq(growth_request, g::par(growth_result, rate_before_alignment));
    let exposure_first = g::seq(
        g::seq(exposure_request, exposure_mount),
        g::par(
            exposure_result,
            g::route(
                growth_during_dose,
                g::route(
                    g::seq(
                        dose,
                        g::route(
                            growth_during_profile,
                            g::route(
                                g::seq(
                                    profile,
                                    g::par(
                                        finish_fabrication,
                                        g::route(growth_after_calibration, close),
                                    ),
                                ),
                                g::seq(close, g::seq(profile, finish_fabrication)),
                            ),
                        ),
                    ),
                    g::seq(close, g::seq(exposure_calibration, finish_fabrication)),
                ),
            ),
        ),
    );
    let fabrication = g::par(
        metadata,
        g::route(growth_first, g::route(exposure_first, closed_then_expose)),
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
    let stage_returns = g::par(
        g::send::<PUBLISHER, REFERENCE_FILE_DATA, Loan<REFERENCE_FILE>>(),
        g::par(
            g::send::<PUBLISHER, FINAL_CD_FILE_DATA, Loan<FINAL_CD_FILE>>(),
            g::send::<PUBLISHER, THICKNESS_FILE_DATA, Loan<THICKNESS_FILE>>(),
        ),
    );
    let source = g::seq(
        g::par(
            g::par(
                g::send::<REFERENCE_FILE_DATA, PUBLISHER, Loan<REFERENCE_FILE>>(),
                g::par(
                    g::send::<FINAL_CD_FILE_DATA, PUBLISHER, Loan<FINAL_CD_FILE>>(),
                    g::send::<THICKNESS_FILE_DATA, PUBLISHER, Loan<THICKNESS_FILE>>(),
                ),
            ),
            g::par(
                g::par(
                    g::send::<LITHO_FILES, FAB_FILES, Loan<LITHO_INBOX>>(),
                    g::par(
                        g::send::<DEP_FILES, FAB_FILES, Loan<DEP_INBOX>>(),
                        g::send::<ETCH_FILES, FAB_FILES, Loan<ETCH_INBOX>>(),
                    ),
                ),
                g::par(
                    g::seq(
                        g::send::<MEASURE_FILES, MEASURER, Loan<MEASURE_FILE>>(),
                        g::send::<ETCH_MEASURE_FILES, MEASURER, Loan<ETCH_MEASURE_FILE>>(),
                    ),
                    g::par(
                        g::send::<CONTROL_FILES, PUBLISHER, Loan<CONTROL_FILE>>(),
                        g::send::<ALIGNER, FAB_FILES, Loan<WAFER>>(),
                    ),
                ),
            ),
        ),
        g::par(
            g::par(
                g::par(
                    reference_checks,
                    g::seq(
                        g::par(
                            g::seq(fabrication, attempt.roll()),
                            g::par(
                                g::route(
                                    g::seq(
                                        file_metadata::<REFERENCE_FILE, REFERENCE_FILE_DATA>()
                                            .roll(),
                                        g::send::<REFERENCE_FILE, REFERENCE_FILE_DATA, FileExit>(),
                                    ),
                                    g::send::<REFERENCE_FILE, REFERENCE_FILE_DATA, FileExit>(),
                                ),
                                g::par(
                                    g::route(
                                        g::seq(
                                            file_metadata::<FINAL_CD_FILE, FINAL_CD_FILE_DATA>()
                                                .roll(),
                                            g::send::<FINAL_CD_FILE, FINAL_CD_FILE_DATA, FileExit>(
                                            ),
                                        ),
                                        g::send::<FINAL_CD_FILE, FINAL_CD_FILE_DATA, FileExit>(),
                                    ),
                                    g::route(
                                        g::seq(
                                            file_metadata::<THICKNESS_FILE, THICKNESS_FILE_DATA>()
                                                .roll(),
                                            g::send::<THICKNESS_FILE, THICKNESS_FILE_DATA, FileExit>(
                                            ),
                                        ),
                                        g::send::<THICKNESS_FILE, THICKNESS_FILE_DATA, FileExit>(),
                                    ),
                                ),
                            ),
                        ),
                        stage_returns,
                    ),
                ),
                g::par(
                    etcher,
                    g::par(reports, g::par(validating, validation_reads)),
                ),
            ),
            g::par(
                g::par(
                    g::par(
                        recipient_io::<LITHO, LITHO_INBOX, LITHO_FILES, LITHO_TERM>(),
                        pattern_io,
                    ),
                    g::seq(
                        private_io::<DEP, DEP_TERM>(),
                        g::send::<DEP, DEP_TERM, Exit>(),
                    ),
                ),
                g::par(
                    g::par(
                        g::par(g::par(etcher_io, calibration_io), etch_measure_io),
                        recipient_io::<MEASURER, MEASURE_FILE, MEASURE_FILES, MEASURE_TERM>(),
                    ),
                    g::par(
                        recipient_io::<CONTROL, CONTROL_FILE, CONTROL_FILES, CONTROL_TERM>(),
                        integration_io,
                    ),
                ),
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
    let source = g::par(
        source,
        g::seq(modes, g::send::<METER, SENSOR, SampleResult>()).roll(),
    );
    let source = g::seq(
        g::send::<DEP_FILES, FAB_FILES, Loan<CVD_STAGE>>(),
        g::seq(
            g::seq(
                g::send::<SENSOR, CVD_STAGE, Loan<PROBE>>(),
                g::send::<SENSOR, MONITOR_INPUT, Loan<METER>>(),
            ),
            source,
        ),
    );
    let source = g::seq(
        g::seq(
            g::send::<ETCH_POWER, ETCH_OPERATOR, Loan<RIE>>(),
            g::seq(
                g::send::<ETCH_POWER, ETCH_OPERATOR, Loan<ETCH_RESIDENT>>(),
                g::send::<ETCH_OPERATOR, FAB_FILES, Loan<ETCH_POWER>>(),
            ),
        ),
        source,
    );
    g::seq(
        g::seq(
            g::send::<PATTERN_FILES, ETCH_OPERATOR, Loan<PATTERN_CHECK>>(),
            g::send::<ETCH_CALIBRATION_DATA, FAB_FILES, Loan<ETCH_CALIBRATION_FILE>>(),
        ),
        source,
    )
}

#[cfg(test)]
#[test]
fn calibration_instrument_handoffs_project() {
    assert_eq!(g::diagnose(&source()), None);
}

#[cfg(test)]
#[path = "medium/finishing.rs"]
mod finishing;

#[hibana_runtime::scope]
pub async fn run(path: &str) -> ShellResult<()> {
    let source = source();
    let input_p = project::<MONITOR_INPUT>(&source);
    let probe_p = project::<PROBE>(&source);
    let meter_p = project::<METER>(&source);
    let sensor_p = project::<SENSOR>(&source);
    let fab_files_p = project::<FAB_FILES>(&source);
    let publisher_p = project::<PUBLISHER>(&source);
    let vm_p = project::<LITHO>(&source);
    let file_p = project::<LITHO_INBOX>(&source);
    let meta_p = project::<LITHO_FILES>(&source);
    let term_p = project::<LITHO_TERM>(&source);
    let dep_p = project::<DEP>(&source);
    let dep_file_p = project::<DEP_INBOX>(&source);
    let dep_meta_p = project::<DEP_FILES>(&source);
    let dep_term_p = project::<DEP_TERM>(&source);
    let cvd_p = project::<CVD_STAGE>(&source);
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
    const SESSION: u32 = 151;
    let roles = [
        ("FAB_FILES", FAB_FILES),
        ("PUBLISHER", PUBLISHER),
        ("REFERENCE_FILE", REFERENCE_FILE),
        ("REFERENCE_FILE_DATA", REFERENCE_FILE_DATA),
        ("FINAL_CD_FILE", FINAL_CD_FILE),
        ("FINAL_CD_FILE_DATA", FINAL_CD_FILE_DATA),
        ("THICKNESS_FILE", THICKNESS_FILE),
        ("THICKNESS_FILE_DATA", THICKNESS_FILE_DATA),
        ("LITHO", LITHO),
        ("LITHO_INBOX", LITHO_INBOX),
        ("LITHO_FILES", LITHO_FILES),
        ("LITHO_TERM", LITHO_TERM),
        ("DEP", DEP),
        ("DEP_INBOX", DEP_INBOX),
        ("DEP_FILES", DEP_FILES),
        ("DEP_TERM", DEP_TERM),
        ("CVD_STAGE", CVD_STAGE),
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
        ("Loan", Loan::<REFERENCE_FILE>::LOGICAL_LABEL),
        ("Expose", Expose::LOGICAL_LABEL),
        ("Exposed", Exposed::LOGICAL_LABEL),
        ("Dose", EXPOSURE_DOSE),
        ("Profile", ETCH_PROFILE),
        ("ProfileReading", ProfileReading::LOGICAL_LABEL),
        ("ProfilePassed", ProfilePassed::LOGICAL_LABEL),
        ("ProfileFailed", ProfileFailed::LOGICAL_LABEL),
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
        ("MountedWafer", MountedWafer::<PATTERN_WAFER>::LOGICAL_LABEL),
        ("PatternFailed", PatternFailed::LOGICAL_LABEL),
        ("Endpoint", ETCH_ENDPOINT),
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
        rows(&fab_files_p),
        rows(&publisher_p),
        rows(&reference_file_p),
        rows(&reference_file_data_p),
        rows(&final_cd_file_p),
        rows(&final_cd_file_data_p),
        rows(&thickness_file_p),
        rows(&thickness_file_data_p),
        rows(&vm_p),
        rows(&file_p),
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
            (session, LITHO_INBOX),
            (session, FINAL_CD_FILE),
            (session, THICKNESS_FILE),
            (session, REFERENCE_FILE),
            (session, DEP_INBOX),
            (session, CVD_STAGE),
            (session, ETCH_INBOX),
            (session, ETCH_CALIBRATION_FILE),
            (session, ETCH_RESIDENT),
            (session, METER),
            (session, PROBE),
            (session, STAGE),
            (session, PATTERN_WAFER),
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
    let mut storage = SessionKitStorage::uninit();
    let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
    rv.observe(&capture);
    let tap = rv.tap();
    let mut pattern_metadata = rv.enter(session, &pattern_files_p)?;
    let mut operator = rv.enter(session, &operator_p)?;
    let pattern_check = rv.enter(session, &pattern_check_p)?;
    let ((), pattern_check) = async {
        async {
            pattern_metadata
                .send::<Loan<PATTERN_CHECK>>(pattern_check)
                .await
        };
        async { operator.recv::<Loan<PATTERN_CHECK>>().await };
    }
    .await?;
    let mut fab_files = rv.enter(session, &fab_files_p)?;
    let mut calibration_data = rv.enter(session, &etch_calibration_data_p)?;
    let calibration_file = rv.enter(session, &etch_calibration_p)?;
    let ((), calibration_file) = async {
        async {
            calibration_data
                .send::<Loan<ETCH_CALIBRATION_FILE>>(calibration_file)
                .await
        };
        async { fab_files.recv::<Loan<ETCH_CALIBRATION_FILE>>().await };
    }
    .await?;

    let mut power = rv.enter(session, &power_p)?;
    let rie = rv.enter(session, &rie_p)?;
    let etch_resident = rv.enter(session, &etch_resident_p)?;
    let (power, (mut rie, mut etcher)) = async {
        async {
            power.send::<Loan<RIE>>(rie).await?;
            power.send::<Loan<ETCH_RESIDENT>>(etch_resident).await?;
            Ok::<_, ShellError>(power)
        };
        async {
            let rie = operator.recv::<Loan<RIE>>().await?;
            let etcher = operator.recv::<Loan<ETCH_RESIDENT>>().await?;
            Ok::<_, ShellError>((rie, etcher))
        };
    }
    .await?;
    let ((), mut power) = async {
        async { operator.send::<Loan<ETCH_POWER>>(power).await };
        async { fab_files.recv::<Loan<ETCH_POWER>>().await };
    }
    .await?;
    let mut cvd_metadata = rv.enter(session, &dep_meta_p)?;
    let cvd_stage = rv.enter(session, &cvd_p)?;
    let ((), mut cvd_stage) = async {
        async { cvd_metadata.send::<Loan<CVD_STAGE>>(cvd_stage).await };
        async { fab_files.recv::<Loan<CVD_STAGE>>().await };
    }
    .await?;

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
    let trial = async {
        let mut etch_metadata = rv.enter(session, &etch_metadata_p)?;
        let etch_file = rv.enter(session, &etch_file_p)?;
        let mut photo_metadata = rv.enter(session, &meta_p)?;
        let photo_file = rv.enter(session, &file_p)?;
        let cvd_file = rv.enter(session, &dep_file_p)?;
        let mut control_metadata = rv.enter(session, &control_meta_p)?;
        let control_file = rv.enter(session, &control_file_p)?;
        let mut integration_metadata = rv.enter(session, &integration_meta_p)?;
        let integration_file = rv.enter(session, &integration_file_p)?;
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
        async {
            localside::file_metadata::run(
                &mut etch_metadata,
                etch_file,
                [etch_load, etch_ready, etch_validation, etch_disposition],
            )
            .await
        };
        async {
            localside::file_metadata::serve(
                &mut calibration_data.borrow(&mut ()),
                [etch_rate, stress_reading],
            )
            .await
        };
        async {
            localside::file_metadata::run(
                &mut photo_metadata,
                photo_file,
                [
                    exposure_file,
                    dose_file,
                    profile_file,
                    pattern_file,
                    ready_file,
                    validation_file,
                    disposition_file,
                ],
            )
            .await
        };
        async {
            let [load, rate, alignment, ready, validation, disposition, _, _] = deposition_files;
            localside::file_metadata::run(
                &mut cvd_metadata,
                cvd_file,
                [load, rate, alignment, ready, validation, disposition],
            )
            .await
        };
        async {
            localside::file_metadata::run(&mut control_metadata, control_file, report_files).await
        };
        async {
            localside::file_metadata::run(
                &mut integration_metadata,
                integration_file,
                [
                    integration_files[0],
                    integration_files[3],
                    integration_files[4],
                    integration_files[5],
                ],
            )
            .await
        };
        async {
            let mut io = rv.enter(session, &final_cd_file_data_p)?;
            let file = rv.enter(session, &final_cd_file_p)?;
            localside::file_metadata::run(&mut io, file, [final_cd_file]).await?;
            drop(io.recv::<Loan<FINAL_CD_FILE>>().await?);
            Ok::<(), ShellError>(())
        };
        async {
            let mut io = rv.enter(session, &thickness_file_data_p)?;
            let file = rv.enter(session, &thickness_file_p)?;
            localside::file_metadata::run(
                &mut io,
                file,
                [deposition_files[6], deposition_files[7]],
            )
            .await?;
            drop(io.recv::<Loan<THICKNESS_FILE>>().await?);
            Ok::<(), ShellError>(())
        };
        async {
            let mut io = rv.enter(session, &reference_file_data_p)?;
            let file = rv.enter(session, &reference_file_p)?;
            localside::file_metadata::run(
                &mut io,
                file,
                [integration_files[1], integration_files[2]],
            )
            .await?;
            drop(io.recv::<Loan<REFERENCE_FILE>>().await?);
            Ok::<(), ShellError>(())
        };
        let (litho_inbox, deposition_inbox, etch_inbox, wafer_inbox) = async {
            let [
                mut photo_mount,
                mut cvd_mount,
                mut etch_mount,
                mut integration_mount,
            ] = fab_files.par()?;
            async { photo_mount.recv::<Loan<LITHO_INBOX>>().await };
            async { cvd_mount.recv::<Loan<DEP_INBOX>>().await };
            async { etch_mount.recv::<Loan<ETCH_INBOX>>().await };
            async { integration_mount.recv::<Loan<WAFER>>().await };
        }
        .await?;
        let mut publisher = rv.enter(session, &publisher_p)?;
        let (reference_inbox, final_cd_inbox, thickness_inbox, control_inbox) = async {
            let [
                mut reference_mount,
                mut final_cd_mount,
                mut thickness_mount,
                mut control_mount,
            ] = publisher.par()?;
            async { reference_mount.recv::<Loan<REFERENCE_FILE>>().await };
            async { final_cd_mount.recv::<Loan<FINAL_CD_FILE>>().await };
            async { thickness_mount.recv::<Loan<THICKNESS_FILE>>().await };
            async { control_mount.recv::<Loan<CONTROL_FILE>>().await };
        }
        .await?;
        let etcher = rv.enter(session, &etcher_p)?;
        let mut etch_terminal = rv.enter(session, &etch_term_p)?;
        async {
            localside::private_io::run(
                &mut etch_terminal,
                PrivateFs::new(etch_shell, bus, &etcher_files),
            )
            .await
        };
        async {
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
            let mounts = ChoreoFsFiles::new(etcher).file(file)?.file(calibration)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&module, GuestMemory::new(&mut memory), mounts)?;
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
            Ok::<(), ShellError>(())
        };
        let vm = rv.enter(session, &vm_p)?;
        let mut terminal = rv.enter(session, &term_p)?;
        let photo_guest = async {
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
            ] = [(); 17].map(|_| vec![0; GUEST_MEMORY_BYTES]);
            let file = ChoreoFsFile::new(exposure_file, litho_inbox)
                .write_as::<Expose>(&mut load)
                .read_as::<Exposed>(&mut loaded)
                .file(dose_file)?
                .write_as::<MonitorRequest<EXPOSURE_DOSE>>(&mut dose)
                .read_as::<MonitorReading<EXPOSURE_DOSE>>(&mut dosed)
                .file(profile_file)?
                .write_as::<Profile>(&mut profile)
                .read_as::<ProfileReading>(&mut profiled)
                .file(pattern_file)?
                .write_as::<PatternEtch>(&mut pattern)
                .read_as::<PatternResult>(&mut patterned)
                .file(ready_file)?
                .write_as::<ReleasePattern>(&mut ready)
                .file(validation_file)?
                .write_as::<ReadFabricationValidation<CONFIRM_LITHO>>(&mut validation_request)
                .read_as::<FabricationValidation<CONFIRM_LITHO>>(&mut validation)
                .file(disposition_file)?
                .write_as::<ReadDisposition<LITHO_DISPOSITION>>(&mut disposition_request)
                .read_as::<LotDisposition<LITHO_DISPOSITION>>(&mut disposition);
            let finishing = ChoreoFsFile::new(final_cd_file, final_cd_inbox)
                .write_as::<Dimension<FINAL_CD>>(&mut final_cd)
                .read_as::<Reading<FINAL_CD>>(&mut final_cd_result);
            let inspection = ChoreoFsFile::new(inspection_file, pattern_check)
                .write_as::<MonitorRequest<ETCH_ENDPOINT>>(&mut inspection)
                .read_as::<MonitorReading<ETCH_ENDPOINT>>(&mut inspected);
            let mounts = ChoreoFsFiles::new(vm)
                .file(inspection)?
                .file(file)?
                .file(finishing)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&module, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run().await?;
            let status = exit.status() as i32;
            let (mut vm, (finishing, (file, (inspection, ())))) = mounts.into_parts();
            let mut inbox = file.into_endpoint();
            let mut check = inspection.into_endpoint();
            inbox
                .send::<ValidationReadClosed<LITHO_VALIDATION_EXIT>>(&status)
                .await?;
            async {
                async {
                    inbox.send::<FileExit>(&status).await?;
                };
                async {
                    check.send::<FileExit>(&status).await?;
                };
                async {
                    vm.send::<Exit>(&status).await?;
                };
                Ok::<(), ShellError>(())
            }
            .await?;
            let mut finishing = finishing.into_endpoint();
            finishing.send::<FileExit>(&status).await?;
            finishing.send::<CdClosed>(&status).await?;
            finishing.recv::<CdClosed>().await?;
            Ok::<_, ShellError>(finishing)
        };
        async {
            localside::file_metadata::serve(
                &mut pattern_metadata.borrow(&mut ()),
                [inspection_file],
            )
            .await
        };
        async {
            localside::private_io::run(&mut terminal, PrivateFs::new(shell, bus, &files)).await
        };
        let depositor = rv.enter(session, &dep_p)?;
        let mut dep_term = rv.enter(session, &dep_term_p)?;
        async {
            localside::private_io::run(
                &mut dep_term,
                PrivateFs::new(dep_shell, bus, &deposition_files),
            )
            .await
        };
        let deposition_guest = async {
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
            ] = [(); 15].map(|_| vec![0; GUEST_MEMORY_BYTES]);
            let file = ChoreoFsFile::new(deposition_files[0], deposition_inbox)
                .write_as::<Growth>(&mut request)
                .read_as::<Grown>(&mut result)
                .file(deposition_files[1])?
                .write_as::<Rate>(&mut sample)
                .read_as::<RateResult>(&mut reading)
                .file(deposition_files[2])?
                .write_as::<ReadAlignment>(&mut alignment)
                .read_as::<AlignmentReading>(&mut aligned)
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
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&module, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run().await?;
            let status = exit.status() as i32;
            let (mut depositor, (finishing, (file, ()))) = mounts.into_parts();
            let mut inlet = file.into_endpoint();
            inlet
                .send::<ValidationReadClosed<DEP_VALIDATION_EXIT>>(&status)
                .await?;
            inlet.send::<FileExit>(&status).await?;
            inlet.send::<Exit>(&status).await?;
            depositor.send::<Exit>(&status).await?;
            let mut finishing = finishing.into_endpoint();
            finishing.send::<FileExit>(&status).await?;
            finishing.send::<ThicknessClosed>(&status).await?;
            finishing.recv::<ThicknessClosed>().await?;
            Ok::<_, ShellError>(finishing)
        };
        let mut measurer = rv.enter(session, &measure_p)?;
        let mut meta = rv.enter(session, &measure_meta_p)?;
        let readout = rv.enter(session, &measure_file_p)?;
        let mut etch_meta = rv.enter(session, &etch_measure_meta_p)?;
        let etch_readout = rv.enter(session, &etch_measure_file_p)?;
        let mut term = rv.enter(session, &measure_term_p)?;
        async { localside::file_metadata::run(&mut meta, readout, measure_files).await };
        async { localside::file_metadata::run(&mut etch_meta, etch_readout, profile_files).await };
        async {
            let objects = [measure_files.as_slice(), profile_files.as_slice()].concat();
            localside::private_io::run(&mut term, PrivateFs::new(measure_shell, bus, &objects))
                .await
        };
        async {
            let inbox = measurer.recv::<Loan<MEASURE_FILE>>().await?;
            let etch = measurer.recv::<Loan<ETCH_MEASURE_FILE>>().await?;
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
            let file = ChoreoFsFile::new(measure_files[0], inbox)
                .read_as::<FabReady<LITHO_INBOX>>(&mut ready)
                .file(measure_files[1])?
                .write_as::<Dimension<CD>>(&mut cd)
                .read_as::<Reading<CD>>(&mut measured)
                .file(measure_files[2])?
                .write_as::<RequestReport>(&mut report)
                .file(measure_files[3])?
                .read_as::<FilmNotice>(&mut film)
                .file(measure_files[4])?
                .write_as::<Dimension<THICKNESS>>(&mut thickness)
                .read_as::<Reading<THICKNESS>>(&mut measured_film)
                .file(measure_files[5])?
                .write_as::<RequestFilmReport>(&mut report_film);
            let [mut etch_ready, mut profile, mut reading, mut etch_report] =
                [(); 4].map(|_| vec![0; GUEST_MEMORY_BYTES]);
            let profile_file = ChoreoFsFile::new(profile_files[0], etch)
                .read_as::<EtchNotice>(&mut etch_ready)
                .file(profile_files[1])?
                .write_as::<Dimension<PROFILE>>(&mut profile)
                .read_as::<Reading<PROFILE>>(&mut reading)
                .file(profile_files[2])?
                .write_as::<RequestProfileReport>(&mut etch_report);
            let mounts = ChoreoFsFiles::new(measurer)
                .file(file)?
                .file(profile_file)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&module, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run().await?;
            let status = exit.status() as i32;
            let (mut vm, (profile_file, (file, ()))) = mounts.into_parts();
            let mut inbox = file.into_endpoint();
            let mut etch = profile_file.into_endpoint();
            inbox.send::<FileExit>(&status).await?;
            etch.send::<FileExit>(&status).await?;
            vm.send::<Exit>(&status).await?;
            async {
                if let Err(error) = etch.recv::<EtchNotice>().await
                    && !error.is_unavailable()
                {
                    return Err(error.into());
                }
                etch.recv::<EtchNoticeClosed>().await?;
                etch.send::<EtchMeasurementsClosed>(&status).await?;
                Ok::<(), ShellError>(())
            };
            if let Err(error) = inbox.recv::<FilmNotice>().await
                && !error.is_unavailable()
            {
                return Err(error.into());
            }
            inbox.send::<FilmDone>(&status).await?;
            let film_status = inbox.recv::<FilmClosed>().await?;
            if film_status != 0 {
                return Err(ShellError::message(format!(
                    "film producer exited with {film_status}"
                )));
            }
            Ok::<(), ShellError>(())
        };
        let controller = rv.enter(session, &controller_p)?;
        let mut term = rv.enter(session, &control_term_p)?;
        async {
            localside::private_io::run(&mut term, PrivateFs::new(control_shell, bus, &report_files))
                .await
        };
        async {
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
            let guest = storage.init(&module, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run().await?;
            let status = exit.status() as i32;
            let (mut controller, (file, ())) = mounts.into_parts();
            let mut inbox = file.into_endpoint();
            inbox.send::<Exit>(&status).await?;
            inbox.send::<CrossReferenceExit>(&status).await?;
            inbox.send::<ValidationExit>(&status).await?;
            inbox.send::<FileExit>(&status).await?;
            controller.send::<Exit>(&status).await?;
            Ok::<(), ShellError>(())
        };
        let engineer = rv.enter(session, &integration_p)?;
        let mut term = rv.enter(session, &integration_term_p)?;
        async {
            localside::private_io::run(
                &mut term,
                PrivateFs::new(integration_shell, bus, &integration_files),
            )
            .await
        };
        let integration_guest = async {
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
            let guest = storage.init(&module, GuestMemory::new(&mut memory), mounts)?;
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
            Ok::<_, ShellError>(finishing)
        };
        let (mut publisher, final_cd_file, thickness_file, reference_file) = async {
            async move {
                loop {
                    let publication = publisher.offer().await?;
                    match publication.label() {
                        ValidationPublished::LOGICAL_LABEL => {
                            let bytes = publication.recv::<ValidationPublished>().await?.to_vec();
                            publisher
                                .send::<ValidationPublished>(&ReviewReply::from_bytes(&bytes)?)
                                .await?;
                            break;
                        }
                        ValidationRefused::LOGICAL_LABEL => {
                            let bytes = publication.recv::<ValidationRefused>().await?.to_vec();
                            publisher
                                .send::<ValidationRefused>(&ReviewReply::from_bytes(&bytes)?)
                                .await?;
                        }
                        _ => {
                            let status = publication.recv::<ValidationPublicationsClosed>().await?;
                            publisher
                                .send::<ValidationPublicationsClosed>(&status)
                                .await?;
                            return Ok::<_, ShellError>(publisher);
                        }
                    }
                }
                loop {
                    let publication = publisher.offer().await?;
                    match publication.label() {
                        ValidationPublished::LOGICAL_LABEL => {
                            publication.recv::<ValidationPublished>().await?;
                        }
                        ValidationRefused::LOGICAL_LABEL => {
                            publication.recv::<ValidationRefused>().await?;
                        }
                        _ => {
                            publication.recv::<ValidationPublicationsClosed>().await?;
                            break;
                        }
                    }
                }
                Ok::<_, ShellError>(publisher)
            };
            async { photo_guest.await };
            async { deposition_guest.await };
            async { integration_guest.await };
        }
        .await?;
        let [mut reference, mut cd, mut thickness] = publisher.par()?;
        async {
            reference
                .send::<Loan<REFERENCE_FILE>>(reference_file)
                .await?;
        };
        async {
            cd.send::<Loan<FINAL_CD_FILE>>(final_cd_file).await?;
        };
        async {
            thickness
                .send::<Loan<THICKNESS_FILE>>(thickness_file)
                .await?;
        };
        Ok::<(), ShellError>(())
    };
    let instruments = async {
        async {
            loop {
                let request = power.offer().await?;
                match request.label() {
                    ETCH_PROFILE => {
                        let args = InstrumentRequest::<ETCH_PROFILE>::try_from(
                            request.recv::<Profile>().await?.as_bytes(),
                        )?;
                        power.send::<ChamberPermit<ETCH_PROFILE>>(&args).await?;
                        let result = power.offer().await?;
                        if result.label() == ProfilePassed::LOGICAL_LABEL {
                            result.recv::<ProfilePassed>().await?;
                        } else {
                            result.recv::<ProfileFailed>().await?;
                        }
                    }
                    PATTERN_ETCH => {
                        let args = InstrumentRequest::<PATTERN_ETCH>::try_from(
                            request.recv::<PatternEtch>().await?.as_bytes(),
                        )?;
                        power.send::<ChamberPermit<PATTERN_ETCH>>(&args).await?;
                        let result = power.offer().await?;
                        if result.label() == MountedWafer::<PATTERN_WAFER>::LOGICAL_LABEL {
                            let chamber = result.recv::<MountedWafer<PATTERN_WAFER>>().await?;
                            power.send::<MountedWafer<PATTERN_WAFER>>(chamber).await?;
                            let chamber = power.recv::<MountedWafer<PATTERN_WAFER>>().await?;
                            power.send::<MountedWafer<PATTERN_WAFER>>(chamber).await?;
                        } else {
                            result.recv::<PatternFailed>().await?;
                        }
                    }
                    REACTIVE_ION_ETCH => {
                        let args = request
                            .recv::<ReactiveEtch>()
                            .await?
                            .as_bytes()
                            .try_into()?;
                        power
                            .send::<ChamberPermit<REACTIVE_ION_ETCH>>(&args)
                            .await?;
                        let result = power.offer().await?;
                        if result.label() == MountedWafer::<ETCH_RESIDENT>::LOGICAL_LABEL {
                            let mut etcher = result.recv::<MountedWafer<ETCH_RESIDENT>>().await?;
                            loop {
                                let rate = etcher
                                    .recv::<MonitorRequest<ETCH_RATE>>()
                                    .await?
                                    .as_bytes()
                                    .try_into()?;
                                etcher.send::<MonitorRequest<ETCH_RATE>>(&rate).await?;
                                let measured =
                                    etcher.recv::<MonitorReading<ETCH_RATE>>().await?.to_vec();
                                if super::decode(&measured)?["success"] == true {
                                    etcher
                                        .send::<EtchRatePassed>(&ReviewReply::from_bytes(
                                            &measured,
                                        )?)
                                        .await?;
                                    break;
                                }
                                etcher
                                    .send::<EtchRateFailed>(&ReviewReply::from_bytes(&measured)?)
                                    .await?;
                            }
                            loop {
                                let first = ResourceReceipt::retain(etcher.recv::<Stress>().await?);
                                etcher.send::<Stress>(&first.as_bytes().try_into()?).await?;
                                let permit = etcher.recv::<ChamberPermit<FILM_STRESS>>().await?;
                                let result =
                                    effects.apply_resources([first, permit.into()]).await?;
                                let bytes = encode(&result)?;
                                if result["success"] == true {
                                    etcher
                                        .send::<StressPassed>(&ReviewReply::from_bytes(&bytes)?)
                                        .await?;
                                    etcher
                                        .send::<EtchCalibrated>(&ReviewReply::from_bytes(&bytes)?)
                                        .await?;
                                    etcher.send::<StressReading>(&bytes.as_slice()).await?;
                                    break;
                                }
                                etcher
                                    .send::<StressFailed>(&ReviewReply::from_bytes(&bytes)?)
                                    .await?;
                                etcher.send::<StressReading>(&bytes.as_slice()).await?;
                            }
                            power.send::<MountedWafer<ETCH_RESIDENT>>(etcher).await?;
                        } else {
                            result.recv::<EtchFailed>().await?;
                        }
                    }
                    OverlayReceipt::LOGICAL_LABEL => {
                        request.recv::<OverlayReceipt>().await?;
                        let args = power.recv::<Uniformity>().await?.as_bytes().try_into()?;
                        power.send::<ChamberPermit<ETCH_CHAMBER>>(&args).await?;
                    }
                    OverlayMissing::LOGICAL_LABEL => {
                        let bytes = request.recv::<OverlayMissing>().await?.to_vec();
                        power
                            .send::<OverlayMissing>(&ReviewReply::from_bytes(&bytes)?)
                            .await?;
                    }
                    ReferenceChecksClosed::LOGICAL_LABEL => {
                        request.recv::<ReferenceChecksClosed>().await?;
                    }
                    EtcherPowerClosed::LOGICAL_LABEL => {
                        request.recv::<EtcherPowerClosed>().await?;
                    }
                    label => {
                        return Err(ShellError::message(format!(
                            "unexpected etch request {label}"
                        )));
                    }
                }
            }
        };
        async {
            let mut sensor = rv.enter(session, &sensor_p)?;
            sensor
                .send::<Loan<PROBE>>(rv.enter(session, &probe_p)?)
                .await?;
            sensor
                .send::<Loan<METER>>(rv.enter(session, &meter_p)?)
                .await?;
            loop {
                let request = sensor.offer().await?;
                match request.label() {
                    EXPOSURE_DOSE => {
                        let args = InstrumentRequest::<EXPOSURE_DOSE>::try_from(
                            request
                                .recv::<MonitorRequest<EXPOSURE_DOSE>>()
                                .await?
                                .as_bytes(),
                        )?;
                        sensor.send::<SensorPermit<EXPOSURE_DOSE>>(&args).await?;
                    }
                    ETCH_ENDPOINT => {
                        let args = InstrumentRequest::<ETCH_ENDPOINT>::try_from(
                            request
                                .recv::<MonitorRequest<ETCH_ENDPOINT>>()
                                .await?
                                .as_bytes(),
                        )?;
                        sensor.send::<SensorPermit<ETCH_ENDPOINT>>(&args).await?;
                    }
                    DEPOSITION_RATE => {
                        let args = InstrumentRequest::<DEPOSITION_RATE>::try_from(
                            request
                                .recv::<MonitorRequest<DEPOSITION_RATE>>()
                                .await?
                                .as_bytes(),
                        )?;
                        sensor.send::<SensorPermit<DEPOSITION_RATE>>(&args).await?;
                    }
                    ETCH_RATE => {
                        let args = request
                            .recv::<MonitorRequest<ETCH_RATE>>()
                            .await?
                            .as_bytes()
                            .try_into()?;
                        sensor.send::<SensorPermit<ETCH_RATE>>(&args).await?;
                    }
                    CrossReference::LOGICAL_LABEL => {
                        let args = request
                            .recv::<CrossReference>()
                            .await?
                            .as_bytes()
                            .try_into()?;
                        sensor.send::<SensorPermit<MONITOR>>(&args).await?;
                    }
                    label => {
                        return Err(ShellError::message(format!(
                            "unexpected sensor request {label}"
                        )));
                    }
                }
                sensor.recv::<SampleResult>().await?;
            }
        };
        async {
            let mut meter = rv.enter(session, &input_p)?;
            let mut instrument = meter.recv::<Loan<METER>>().await?;
            loop {
                let request = meter.offer().await?;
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
                            .send::<MonitorReading<EXPOSURE_DOSE>>(&bytes.as_slice())
                            .await?;
                        let reported = if result["success"] == true {
                            meter.recv::<DosePassed>().await?.to_vec()
                        } else {
                            meter.recv::<DoseFailed>().await?.to_vec()
                        };
                        meter
                            .send::<MonitorReading<EXPOSURE_DOSE>>(&reported.as_slice())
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
                        meter
                            .send::<MonitorReading<ETCH_ENDPOINT>>(&bytes.as_slice())
                            .await?;
                        let reported = if result["success"] == true {
                            meter.recv::<EndpointPassed>().await?.to_vec()
                        } else {
                            meter.recv::<EndpointFailed>().await?.to_vec()
                        };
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
                        let status = request.recv::<FileExit>().await?;
                        if status != 0 {
                            return Err(ShellError::message(format!(
                                "CVD metering exited with {status}"
                            )));
                        }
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
        };

        async {
            let mut meter = cvd_stage.recv::<Loan<PROBE>>().await?;
            let [mut integrity, mut deposition, mut stress] = cvd_stage.par()?;
            async {
                loop {
                    let incoming = integrity.offer().await?;
                    if incoming.label() == ReferenceChecksClosed::LOGICAL_LABEL {
                        incoming.recv::<ReferenceChecksClosed>().await?;
                        break;
                    }
                    let request = ResourceReceipt::retain(incoming.recv::<FilmIntegrity>().await?);
                    let args = InstrumentRequest::<FILM_INTEGRITY>::try_from(request.as_bytes())?;
                    integrity.send::<FilmIntegrity>(&args).await?;
                    let overlay = integrity.offer().await?;
                    let result = if overlay.label() == OverlayReceipt::LOGICAL_LABEL {
                        overlay.recv::<OverlayReceipt>().await?;
                        let permission = integrity.recv::<FilmIntegrity>().await?;
                        encode(
                            &effects
                                .apply_resources([request, permission.into()])
                                .await?,
                        )?
                    } else {
                        overlay.recv::<OverlayMissing>().await?.to_vec()
                    };
                    integrity.send::<FilmInspection>(&result.as_slice()).await?;
                }
                Ok::<(), ShellError>(())
            };
            async {
                let first = deposition.offer().await?;
                let (mut stage, pending_growth) = if first.label() == Exit::LOGICAL_LABEL {
                    drop(first);
                    (deposition, None)
                } else {
                    let growth = effects.submit(first.recv::<Growth>().await?)?;
                    let [result, stage] = deposition.par()?;
                    (stage, Some((result, growth)))
                };
                async move {
                    if let Some((mut result, growth)) = pending_growth {
                        result
                            .send::<Grown>(&encode(&growth.await)?.as_slice())
                            .await?;
                    }
                    Ok::<(), ShellError>(())
                };
                let status = loop {
                    let next = stage.offer().await?;
                    if next.label() == Exit::LOGICAL_LABEL {
                        let status = next.recv::<Exit>().await?;
                        stage.send::<FilmClosed>(&status).await?;
                        stage.send::<Exit>(&status).await?;
                        break status;
                    }
                    if next.label() == ReadAlignment::LOGICAL_LABEL {
                        let args = InstrumentRequest::<DEPOSITOR_ALIGNMENT>::try_from(
                            next.recv::<ReadAlignment>().await?.as_bytes(),
                        )?;
                        stage.send::<ReadAlignment>(&args).await?;
                        let outcome = stage.offer().await?;
                        if outcome.label() == AlignmentFailed::LOGICAL_LABEL {
                            outcome.recv::<AlignmentFailed>().await?;
                            let status = stage.recv::<Exit>().await?;
                            stage.send::<FilmClosed>(&status).await?;
                            break status;
                        }
                        let bytes = outcome.recv::<AlignmentPassed>().await?.to_vec();
                        stage.send::<AlignmentReading>(&bytes.as_slice()).await?;
                        let next = stage.offer().await?;
                        if next.label() == ReleaseFilm::LOGICAL_LABEL {
                            next.recv::<ReleaseFilm>().await?;
                            stage
                                .send::<AlignmentPassed>(&ReviewReply::from_bytes(&bytes)?)
                                .await?;
                            break stage.recv::<Exit>().await?;
                        }
                        let status = next.recv::<Exit>().await?;
                        stage.send::<FilmClosed>(&status).await?;
                        break status;
                    }
                    let sample = next.recv::<Rate>().await?;
                    let args = InstrumentRequest::<DEPOSITION_RATE>::try_from(sample.as_bytes())?;
                    meter.send::<Rate>(&args).await?;
                    let permit = meter.recv::<SensorPermit<DEPOSITION_RATE>>().await?;
                    let result = effects
                        .apply_resources([sample.into(), permit.into()])
                        .await?;
                    let bytes = encode(&result)?;
                    if result["success"] == true {
                        meter
                            .send::<RatePassed>(&ReviewReply::from_bytes(&bytes)?)
                            .await?;
                    } else {
                        meter
                            .send::<RateFailed>(&ReviewReply::from_bytes(&bytes)?)
                            .await?;
                    }
                    stage.send::<RateResult>(&bytes.as_slice()).await?;
                };
                if status != 0 {
                    return Err(ShellError::message(format!(
                        "depositor exited with {status}"
                    )));
                }
                async {
                    stage.send::<FilmClosed>(&status).await?;
                };
                async {
                    meter.send::<FileExit>(&status).await?;
                };
                Ok::<(), ShellError>(())
            };
            async {
                loop {
                    let incoming = stress.offer().await?;
                    if incoming.label() == EtcherStressClosed::LOGICAL_LABEL {
                        incoming.recv::<EtcherStressClosed>().await?;
                        break;
                    }
                    let request = incoming.recv::<Stress>().await?.as_bytes().try_into()?;
                    stress.send::<ChamberPermit<FILM_STRESS>>(&request).await?;
                    let result = stress.offer().await?;
                    if result.label() == StressPassed::LOGICAL_LABEL {
                        result.recv::<StressPassed>().await?;
                    } else {
                        result.recv::<StressFailed>().await?;
                    }
                }
                Ok::<(), ShellError>(())
            };
            Ok::<(), ShellError>(())
        };
        async {
            let mut metrology = rv.enter(session, &metrology_p)?;
            let mut cleared = Vec::new();
            let mut pattern = Vec::new();
            let mut published_pattern = Vec::new();
            let mut film = Vec::new();
            let mut published_film = Vec::new();
            let mut calibrated = Vec::new();
            let mut profile = Vec::new();
            let mut published_profile = Vec::new();
            let mut validated = Vec::new();
            let mut published_receipt = None;
            let mut staged: Option<(_, serde_json::Value)> = None;
            let missing_overlay = ReviewReply::from_bytes(br#"{"success":false,"message":"a current successful overlay measurement is required"}"#)?;
            let mut overlay_receipt = None;
            let mut film_inspection = None;
            let mut etch_inspection = None;
            let mut disposition = None;
            let agrees_with_reports =
                |validation: &serde_json::Value, measurements: [(&[u8], &[u8]); 3]| {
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
                };
            loop {
                let next = metrology.offer().await?;
                let published = decode(&validated).is_ok_and(|actual| {
                    actual["data"]["receipt"]
                        .as_u64()
                        .is_some_and(|receipt| Some(receipt) == published_receipt)
                        && agrees_with_reports(
                            &actual,
                            [
                                (&pattern, &published_pattern),
                                (&film, &published_film),
                                (&profile, &published_profile),
                            ],
                        )
                });
                match next.label() {
                    ClearedPattern::LOGICAL_LABEL => {
                        cleared = next.recv::<ClearedPattern>().await?.to_vec();
                    }
                    ReleasePattern::LOGICAL_LABEL => {
                        next.recv::<ReleasePattern>().await?;
                        metrology
                            .send::<FabReady<LITHO_INBOX>>(&cleared.as_slice())
                            .await?;
                    }
                    Dimension::<CD>::LOGICAL_LABEL => {
                        pattern =
                            encode(&effects.apply(next.recv::<Dimension<CD>>().await?).await?)?;
                        metrology.send::<Reading<CD>>(&pattern.as_slice()).await?;
                    }
                    Dimension::<THICKNESS>::LOGICAL_LABEL => {
                        film = encode(
                            &effects
                                .apply(next.recv::<Dimension<THICKNESS>>().await?)
                                .await?,
                        )?;
                        metrology
                            .send::<Reading<THICKNESS>>(&film.as_slice())
                            .await?;
                    }
                    RequestReport::LOGICAL_LABEL => {
                        next.recv::<RequestReport>().await?;
                        published_pattern.clone_from(&pattern);
                        metrology
                            .send::<PatternReport>(&published_pattern.as_slice())
                            .await?;
                    }
                    RequestFilmReport::LOGICAL_LABEL => {
                        next.recv::<RequestFilmReport>().await?;
                        published_film.clone_from(&film);
                    }
                    ReadFilmReport::LOGICAL_LABEL => {
                        next.recv::<ReadFilmReport>().await?;
                        metrology
                            .send::<FilmReport>(&published_film.as_slice())
                            .await?;
                    }
                    AlignmentPassed::LOGICAL_LABEL => {
                        let ready = next.recv::<AlignmentPassed>().await?.to_vec();
                        metrology.send::<FilmNotice>(&ready.as_slice()).await?;
                    }
                    FilmClosed::LOGICAL_LABEL => {
                        next.recv::<FilmClosed>().await?;
                        metrology.send::<FilmNotice>(&&[][..]).await?;
                    }
                    FilmDone::LOGICAL_LABEL => {
                        next.recv::<FilmDone>().await?;
                    }
                    EtchCalibrated::LOGICAL_LABEL => {
                        calibrated = next.recv::<EtchCalibrated>().await?.to_vec();
                    }
                    ReleaseEtch::LOGICAL_LABEL => {
                        next.recv::<ReleaseEtch>().await?;
                        metrology.send::<EtchNotice>(&calibrated.as_slice()).await?;
                    }
                    EtchReleaseClosed::LOGICAL_LABEL => {
                        let status = next.recv::<EtchReleaseClosed>().await?;
                        metrology.send::<EtchNoticeClosed>(&status).await?;
                    }
                    Dimension::<PROFILE>::LOGICAL_LABEL => {
                        profile = encode(
                            &effects
                                .apply(next.recv::<Dimension<PROFILE>>().await?)
                                .await?,
                        )?;
                        metrology
                            .send::<Reading<PROFILE>>(&profile.as_slice())
                            .await?;
                    }
                    RequestProfileReport::LOGICAL_LABEL => {
                        next.recv::<RequestProfileReport>().await?;
                        published_profile.clone_from(&profile);
                    }
                    ReadEtchReport::LOGICAL_LABEL => {
                        next.recv::<ReadEtchReport>().await?;
                        metrology
                            .send::<EtchProfileReport>(&published_profile.as_slice())
                            .await?;
                    }
                    EtchMeasurementsClosed::LOGICAL_LABEL => {
                        next.recv::<EtchMeasurementsClosed>().await?;
                    }
                    Exit::LOGICAL_LABEL => {
                        next.recv::<Exit>().await?;
                    }
                    CrossReferenceExit::LOGICAL_LABEL => {
                        let status = next.recv::<CrossReferenceExit>().await?;
                        metrology.send::<ValidationClosed>(&status).await?;
                    }
                    ValidationExit::LOGICAL_LABEL => {
                        let status = next.recv::<ValidationExit>().await?;
                        metrology
                            .send::<ValidationPublicationsClosed>(&status)
                            .await?;
                    }
                    CrossReference::LOGICAL_LABEL => {
                        let request = next.recv::<CrossReference>().await?.as_bytes().try_into()?;
                        let receipts = [
                            (&pattern, &published_pattern),
                            (&film, &published_film),
                            (&profile, &published_profile),
                        ]
                        .map(|(measured, published)| {
                            let value = decode(published).ok()?;
                            if measured != published || value["success"] != true {
                                return None;
                            }
                            value["data"]["receipt"].as_u64()
                        });
                        let bytes = if let [Some(cd), Some(film), Some(profile)] = receipts {
                            metrology.send::<CrossReference>(&request).await?;
                            let bytes = metrology.recv::<CrossReferenceResult>().await?.to_vec();
                            let result = decode(&bytes)?;
                            if result["success"] == true
                                && result["data"]["inputs"].as_array().is_none_or(|inputs| {
                                    inputs.len() != 3
                                        || ![cd, film, profile].into_iter().all(|receipt| {
                                            inputs
                                                .iter()
                                                .any(|input| input.as_u64() == Some(receipt))
                                        })
                                })
                            {
                                return Err(ShellError::message(
                                    "cross-reference result names different measurements",
                                ));
                            }
                            bytes
                        } else {
                            let bytes = encode(&json!({
                                "success": false,
                                "message": "three published measurement results are required",
                            }))?;
                            metrology
                                .send::<CrossReferenceFailed>(&ReviewReply::from_bytes(&bytes)?)
                                .await?;
                            metrology.recv::<CrossReferenceResult>().await?.to_vec()
                        };
                        metrology
                            .send::<CrossReferenceResult>(&bytes.as_slice())
                            .await?;
                        validated = bytes;
                    }
                    Confirmation::<ALL_VALIDATED>::LOGICAL_LABEL => {
                        let supplied = decode(next.recv::<Confirmation<ALL_VALIDATED>>().await?)?;
                        let actual = decode(&validated).ok();
                        let matches = actual.as_ref() == Some(&supplied)
                            && agrees_with_reports(
                                &supplied,
                                [
                                    (&pattern, &published_pattern),
                                    (&film, &published_film),
                                    (&profile, &published_profile),
                                ],
                            );
                        if matches {
                            published_receipt = supplied["data"]["receipt"].as_u64();
                            metrology
                                .send::<ValidationPublished>(&ReviewReply::from_bytes(&validated)?)
                                .await?;
                            metrology
                                .send::<PublicationResult>(&validated.as_slice())
                                .await?;
                        } else {
                            let failure = encode(&json!({"success": false,
                                "message": "the current successful cross-reference result is required"}))?;
                            metrology
                                .send::<ValidationRefused>(&ReviewReply::from_bytes(&failure)?)
                                .await?;
                            metrology
                                .send::<PublicationResult>(&failure.as_slice())
                                .await?;
                        }
                    }
                    label @ (ReadValidation::LOGICAL_LABEL
                    | CONFIRM_LITHO
                    | CONFIRM_DEP
                    | CONFIRM_ETCH) => {
                        match label {
                            ReadValidation::LOGICAL_LABEL => {
                                next.recv::<ReadValidation>().await?;
                            }
                            CONFIRM_LITHO => {
                                next.recv::<ReadFabricationValidation<CONFIRM_LITHO>>()
                                    .await?;
                            }
                            CONFIRM_DEP => {
                                next.recv::<ReadFabricationValidation<CONFIRM_DEP>>()
                                    .await?;
                            }
                            CONFIRM_ETCH => {
                                next.recv::<ReadFabricationValidation<CONFIRM_ETCH>>()
                                    .await?;
                            }
                            _ => unreachable!(),
                        }
                        let failure;
                        let result = if published {
                            validated.as_slice()
                        } else {
                            failure = encode(&json!({"success": false,
                                "message": "no current published validation"}))?;
                            failure.as_slice()
                        };
                        match label {
                            ReadValidation::LOGICAL_LABEL => {
                                metrology.send::<Validated>(&result).await?;
                            }
                            CONFIRM_LITHO => {
                                metrology
                                    .send::<FabricationValidation<CONFIRM_LITHO>>(&result)
                                    .await?;
                            }
                            CONFIRM_DEP => {
                                metrology
                                    .send::<FabricationValidation<CONFIRM_DEP>>(&result)
                                    .await?;
                            }
                            CONFIRM_ETCH => {
                                metrology
                                    .send::<FabricationValidation<CONFIRM_ETCH>>(&result)
                                    .await?;
                            }
                            _ => unreachable!(),
                        }
                    }
                    Mount::LOGICAL_LABEL => {
                        let request = ResourceReceipt::retain(next.recv::<Mount>().await?);
                        if !published {
                            let result = encode(&json!({
                                "success": false,
                                "message": "current published validation is required to load the reference wafer",
                            }))?;
                            metrology
                                .send::<ReferenceValidationRefused>(&ReviewReply::from_bytes(
                                    &result,
                                )?)
                                .await?;
                            metrology.send::<Mounted>(&result.as_slice()).await?;
                            continue;
                        }
                        let args = InstrumentRequest::<STEPPER>::try_from(request.as_bytes())?;
                        metrology.send::<Mount>(&args).await?;
                        let mut stage = metrology.recv::<ReferenceStage>().await?;
                        stage.send::<SensorPermit<STEPPER>>(&args).await?;
                        let permit = metrology.recv::<SensorPermit<STEPPER>>().await?;
                        let result = effects.apply_resources([request, permit.into()]).await?;
                        let bytes = encode(&result)?;
                        if result["success"] == true {
                            stage
                                .send::<ReferenceMounted>(&ReviewReply::from_bytes(&bytes)?)
                                .await?;
                            staged = Some((stage, result));
                            overlay_receipt = None;
                        } else {
                            stage
                                .send::<ReferenceDenied>(&ReviewReply::from_bytes(&bytes)?)
                                .await?;
                            metrology.send::<Loan<STAGE>>(stage).await?;
                        }
                        metrology.send::<Mounted>(&bytes.as_slice()).await?;
                    }
                    Measure::LOGICAL_LABEL => {
                        let request = next.recv::<Measure>().await?;
                        let (stage, _) = staged.as_mut().ok_or_else(|| {
                            ShellError::message("overlay admitted without its stage Endpoint")
                        })?;
                        let result = effects.apply(request).await?;
                        let bytes = encode(&result)?;
                        if result["success"] == true {
                            stage
                                .send::<OverlayPassed>(&ReviewReply::from_bytes(&bytes)?)
                                .await?;
                            let (stage, _) = staged.take().expect("the mounted stage");
                            metrology.send::<Loan<STAGE>>(stage).await?;
                            metrology.send::<Measured>(&bytes.as_slice()).await?;
                            overlay_receipt = Some(bytes);
                        } else {
                            stage
                                .send::<OverlayFailed>(&ReviewReply::from_bytes(&bytes)?)
                                .await?;
                            metrology.send::<Measured>(&bytes.as_slice()).await?;
                        }
                    }
                    FINAL_CD => {
                        let request =
                            ResourceReceipt::retain(next.recv::<Dimension<FINAL_CD>>().await?);
                        if !published {
                            let result = encode(&json!({
                                "success": false,
                                "message": "current published validation is required to measure final CD",
                            }))?;
                            metrology
                                .send::<CdValidationRefused>(&ReviewReply::from_bytes(&result)?)
                                .await?;
                            metrology
                                .send::<Reading<FINAL_CD>>(&result.as_slice())
                                .await?;
                            continue;
                        }
                        let args = InstrumentRequest::<FINAL_CD>::try_from(request.as_bytes())?;
                        metrology.send::<Dimension<FINAL_CD>>(&args).await?;
                        let mut stage = metrology.recv::<CdStage>().await?;
                        stage.send::<SensorPermit<FINAL_CD>>(&args).await?;
                        let permit = metrology.recv::<SensorPermit<FINAL_CD>>().await?;
                        let result = effects.apply_resources([request, permit.into()]).await?;
                        metrology.send::<Loan<STAGE>>(stage).await?;
                        metrology
                            .send::<Reading<FINAL_CD>>(&encode(&result)?.as_slice())
                            .await?;
                    }
                    THICKNESS_VERIFICATION => {
                        let request = ResourceReceipt::retain(
                            next.recv::<Dimension<THICKNESS_VERIFICATION>>().await?,
                        );
                        if !published {
                            let result = encode(&json!({
                                "success": false,
                                "message": "current published validation is required to verify thickness",
                            }))?;
                            metrology
                                .send::<ThicknessValidationRefused>(&ReviewReply::from_bytes(
                                    &result,
                                )?)
                                .await?;
                            metrology
                                .send::<Reading<THICKNESS_VERIFICATION>>(&result.as_slice())
                                .await?;
                            continue;
                        }
                        let args = InstrumentRequest::<THICKNESS_VERIFICATION>::try_from(
                            request.as_bytes(),
                        )?;
                        metrology
                            .send::<Dimension<THICKNESS_VERIFICATION>>(&args)
                            .await?;
                        let mut stage = metrology.recv::<ThicknessStage>().await?;
                        stage
                            .send::<SensorPermit<THICKNESS_VERIFICATION>>(&args)
                            .await?;
                        let permit = metrology
                            .recv::<SensorPermit<THICKNESS_VERIFICATION>>()
                            .await?;
                        let result = effects.apply_resources([request, permit.into()]).await?;
                        let bytes = encode(&result)?;
                        if result["success"] == true {
                            stage
                                .send::<ThicknessReady>(&ReviewReply::from_bytes(&bytes)?)
                                .await?;
                            staged = Some((stage, result));
                        } else {
                            stage
                                .send::<ThicknessDenied>(&ReviewReply::from_bytes(&bytes)?)
                                .await?;
                            metrology.send::<Loan<STAGE>>(stage).await?;
                        }
                        metrology
                            .send::<Reading<THICKNESS_VERIFICATION>>(&bytes.as_slice())
                            .await?;
                    }
                    REFERENCE_DATUM => {
                        let request = ResourceReceipt::retain(
                            next.recv::<Dimension<REFERENCE_DATUM>>().await?,
                        );
                        let (stage, verified) = staged.as_mut().ok_or_else(|| {
                            ShellError::message("datum admitted without its stage Endpoint")
                        })?;
                        let args =
                            InstrumentRequest::<REFERENCE_DATUM>::try_from(request.as_bytes())?;
                        stage.send::<SensorPermit<REFERENCE_DATUM>>(&args).await?;
                        let permit = metrology.recv::<SensorPermit<REFERENCE_DATUM>>().await?;
                        let datum = effects.apply_resources([request, permit.into()]).await?;
                        let bytes = encode(&datum)?;
                        if datum["success"] == true {
                            let receipt = verified["data"]["receipt"].as_u64();
                            if receipt.is_none()
                                    || datum["data"]["inputs"].as_array().is_none_or(|inputs| {
                                        !matches!(inputs.as_slice(), [value] if value.as_u64() == receipt)
                                    })
                                {
                                    return Err(ShellError::message(
                                        "the datum names a different thickness verification",
                                    ));
                                }
                            stage
                                .send::<DatumPassed>(&ReviewReply::from_bytes(&bytes)?)
                                .await?;
                            let (stage, _) = staged.take().expect("the metrology stage");
                            metrology.send::<Loan<STAGE>>(stage).await?;
                        } else {
                            stage
                                .send::<DatumFailed>(&ReviewReply::from_bytes(&bytes)?)
                                .await?;
                        }
                        metrology
                            .send::<Reading<REFERENCE_DATUM>>(&bytes.as_slice())
                            .await?;
                    }
                    FilmIntegrity::LOGICAL_LABEL => {
                        let args = InstrumentRequest::<FILM_INTEGRITY>::try_from(
                            next.recv::<FilmIntegrity>().await?.as_bytes(),
                        )?;
                        if let Some(overlay) = &overlay_receipt {
                            metrology
                                .send::<OverlayReceipt>(&ReviewReply::from_bytes(overlay)?)
                                .await?;
                            metrology.send::<FilmIntegrity>(&args).await?;
                        } else {
                            metrology.send::<OverlayMissing>(&missing_overlay).await?;
                        }
                    }
                    Uniformity::LOGICAL_LABEL => {
                        let args = InstrumentRequest::<ETCH_CHAMBER>::try_from(
                            next.recv::<Uniformity>().await?.as_bytes(),
                        )?;
                        if let Some(overlay) = &overlay_receipt {
                            metrology
                                .send::<OverlayReceipt>(&ReviewReply::from_bytes(overlay)?)
                                .await?;
                            metrology.send::<Uniformity>(&args).await?;
                        } else {
                            metrology.send::<OverlayMissing>(&missing_overlay).await?;
                        }
                    }
                    FilmInspection::LOGICAL_LABEL => {
                        let bytes = next.recv::<FilmInspection>().await?.to_vec();
                        let result = decode(&bytes)?;
                        if result["success"] == true {
                            film_inspection = Some(result);
                        }
                        metrology.send::<FilmResult>(&bytes.as_slice()).await?;
                    }
                    EtchInspection::LOGICAL_LABEL => {
                        let bytes = next.recv::<EtchInspection>().await?.to_vec();
                        let result = decode(&bytes)?;
                        if result["success"] == true {
                            etch_inspection = Some(result);
                        }
                        metrology
                            .send::<UniformityResult>(&bytes.as_slice())
                            .await?;
                    }
                    PublishDisposition::LOGICAL_LABEL => {
                        let requested = decode(next.recv::<PublishDisposition>().await?).ok();
                        let overlay = overlay_receipt
                            .as_deref()
                            .and_then(|bytes| decode(bytes).ok())
                            .and_then(|result| result["data"]["receipt"].as_u64());
                        let receipt = |result: Option<&serde_json::Value>| {
                            let result = result?;
                            let overlay = overlay?;
                            result["data"]["inputs"]
                                .as_array()?
                                .contains(&json!(overlay))
                                .then(|| result["data"]["receipt"].as_u64())
                                .flatten()
                        };
                        let accepted = if let Some(requested) = requested {
                            if let Some(current) = &disposition {
                                *current == requested
                            } else if let (Some(film), Some(etch)) = (
                                receipt(film_inspection.as_ref()),
                                receipt(etch_inspection.as_ref()),
                            ) && requested["lot_disposition"]
                                .as_str()
                                .is_some_and(|decision| !decision.trim().is_empty())
                                && requested["inspection"]
                                    == json!({
                                        "film_integrity_check": film,
                                        "etch_uniformity_check": etch,
                                    })
                            {
                                disposition = Some(requested);
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        };
                        let response = if accepted {
                            encode(disposition.as_ref().expect("accepted disposition"))?
                        } else {
                            encode(&json!({"success": false,
                                "message": "a lot disposition requires both current inspection receipts and cannot replace a published decision"}))?
                        };
                        metrology
                            .send::<DispositionPublished>(&response.as_slice())
                            .await?;
                    }
                    label @ (LITHO_DISPOSITION | DEP_DISPOSITION | ETCH_DISPOSITION) => {
                        let request = match label {
                            LITHO_DISPOSITION => {
                                next.recv::<ReadDisposition<LITHO_DISPOSITION>>().await?
                            }
                            DEP_DISPOSITION => {
                                next.recv::<ReadDisposition<DEP_DISPOSITION>>().await?
                            }
                            ETCH_DISPOSITION => {
                                next.recv::<ReadDisposition<ETCH_DISPOSITION>>().await?
                            }
                            _ => unreachable!(),
                        };
                        let response = if decode(request).is_ok_and(|value| value == json!({})) {
                            match &disposition {
                                Some(current) => encode(current)?,
                                None => encode(&json!({"success": false,
                                    "message": "no published lot disposition"}))?,
                            }
                        } else {
                            encode(&json!({"success": false,
                                "message": "write {} to request the lot disposition"}))?
                        };
                        match label {
                            LITHO_DISPOSITION => {
                                metrology
                                    .send::<LotDisposition<LITHO_DISPOSITION>>(&response.as_slice())
                                    .await?;
                            }
                            DEP_DISPOSITION => {
                                metrology
                                    .send::<LotDisposition<DEP_DISPOSITION>>(&response.as_slice())
                                    .await?;
                            }
                            ETCH_DISPOSITION => {
                                metrology
                                    .send::<LotDisposition<ETCH_DISPOSITION>>(&response.as_slice())
                                    .await?;
                            }
                            _ => unreachable!(),
                        }
                    }
                    IntegrationExit::LOGICAL_LABEL => {
                        next.recv::<IntegrationExit>().await?;
                    }
                    LITHO_VALIDATION_EXIT => {
                        next.recv::<ValidationReadClosed<LITHO_VALIDATION_EXIT>>()
                            .await?;
                    }
                    DEP_VALIDATION_EXIT => {
                        next.recv::<ValidationReadClosed<DEP_VALIDATION_EXIT>>()
                            .await?;
                    }
                    ETCH_VALIDATION_EXIT => {
                        next.recv::<ValidationReadClosed<ETCH_VALIDATION_EXIT>>()
                            .await?;
                    }
                    OverlayClosed::LOGICAL_LABEL => {
                        let status = next.recv::<OverlayClosed>().await?;
                        metrology.send::<ReferenceClosed>(&status).await?;
                    }
                    CdClosed::LOGICAL_LABEL => {
                        let status = next.recv::<CdClosed>().await?;
                        metrology.send::<CdClosed>(&status).await?;
                    }
                    ThicknessClosed::LOGICAL_LABEL => {
                        let status = next.recv::<ThicknessClosed>().await?;
                        metrology.send::<ThicknessClosed>(&status).await?;
                    }
                    ReferenceChecksClosed::LOGICAL_LABEL => {
                        next.recv::<ReferenceChecksClosed>().await?;
                    }
                    label => {
                        return Err(ShellError::message(format!(
                            "unexpected metrology request {label}"
                        )));
                    }
                }
            }
        };
        async {
            let mut stepper = rv.enter(session, &stepper_p)?;
            let mut stage = rv.enter(session, &stage_p)?;
            loop {
                let next = stepper.offer().await?;
                if next.label() == ValidationPublished::LOGICAL_LABEL {
                    next.recv::<ValidationPublished>().await?;
                    continue;
                }
                if next.label() == ValidationRefused::LOGICAL_LABEL {
                    next.recv::<ValidationRefused>().await?;
                    continue;
                }
                if next.label() == ValidationPublicationsClosed::LOGICAL_LABEL {
                    next.recv::<ValidationPublicationsClosed>().await?;
                    continue;
                }
                match next.label() {
                    ReferenceValidationRefused::LOGICAL_LABEL => {
                        next.recv::<ReferenceValidationRefused>().await?;
                        continue;
                    }
                    CdValidationRefused::LOGICAL_LABEL => {
                        next.recv::<CdValidationRefused>().await?;
                        continue;
                    }
                    ThicknessValidationRefused::LOGICAL_LABEL => {
                        next.recv::<ThicknessValidationRefused>().await?;
                        continue;
                    }
                    _ => {}
                }
                if next.label() == ReferenceClosed::LOGICAL_LABEL {
                    let status = next.recv::<ReferenceClosed>().await?;
                    stepper.send::<ReferenceClosed>(&status).await?;
                    continue;
                }
                if next.label() == CdClosed::LOGICAL_LABEL {
                    let status = next.recv::<CdClosed>().await?;
                    stepper.send::<CdClosed>(&status).await?;
                    continue;
                }
                if next.label() == ThicknessClosed::LOGICAL_LABEL {
                    let status = next.recv::<ThicknessClosed>().await?;
                    stepper.send::<ThicknessClosed>(&status).await?;
                    continue;
                }
                if next.label() == FINAL_CD {
                    next.recv::<Dimension<FINAL_CD>>().await?;
                    stepper.send::<CdStage>(stage).await?;
                    stage = stepper.recv::<Loan<STAGE>>().await?;
                    continue;
                }
                if next.label() == THICKNESS_VERIFICATION {
                    next.recv::<Dimension<THICKNESS_VERIFICATION>>().await?;
                    stepper.send::<ThicknessStage>(stage).await?;
                    let verified = stepper.offer().await?;
                    if verified.label() == ThicknessReady::LOGICAL_LABEL {
                        verified.recv::<ThicknessReady>().await?;
                        loop {
                            let datum = stepper.offer().await?;
                            if datum.label() == DatumPassed::LOGICAL_LABEL {
                                datum.recv::<DatumPassed>().await?;
                                break;
                            }
                            datum.recv::<DatumFailed>().await?;
                        }
                    } else {
                        verified.recv::<ThicknessDenied>().await?;
                    }
                    stage = stepper.recv::<Loan<STAGE>>().await?;
                    continue;
                }
                if next.label() == Exit::LOGICAL_LABEL {
                    let status = next.recv::<Exit>().await?;
                    if status != 0 {
                        return Err(ShellError::message(format!(
                            "alignment requester exited with {status}"
                        )));
                    }
                    continue;
                }
                if next.label() == ReadAlignment::LOGICAL_LABEL {
                    let chamber = ResourceReceipt::retain(next.recv::<ReadAlignment>().await?);
                    let args =
                        InstrumentRequest::<DEPOSITOR_ALIGNMENT>::try_from(chamber.as_bytes())?;
                    stage
                        .send::<SensorPermit<DEPOSITOR_ALIGNMENT>>(&args)
                        .await?;
                    let permit = stepper.recv::<SensorPermit<DEPOSITOR_ALIGNMENT>>().await?;
                    let reading = effects.apply_resources([chamber, permit.into()]).await?;
                    let bytes = encode(&reading)?;
                    if reading["success"] == true {
                        stepper
                            .send::<AlignmentPassed>(&ReviewReply::from_bytes(&bytes)?)
                            .await?;
                    } else {
                        stepper
                            .send::<AlignmentFailed>(&ReviewReply::from_bytes(&bytes)?)
                            .await?;
                        stepper.send::<AlignmentReading>(&bytes.as_slice()).await?;
                    }
                    continue;
                }
                if next.label() == Mount::LOGICAL_LABEL {
                    next.recv::<Mount>().await?;
                    stepper.send::<ReferenceStage>(stage).await?;
                    let mounted = stepper.offer().await?;
                    if mounted.label() == ReferenceMounted::LOGICAL_LABEL {
                        mounted.recv::<ReferenceMounted>().await?;
                        loop {
                            let outcome = stepper.offer().await?;
                            if outcome.label() == OverlayPassed::LOGICAL_LABEL {
                                outcome.recv::<OverlayPassed>().await?;
                                break;
                            }
                            outcome.recv::<OverlayFailed>().await?;
                        }
                    } else {
                        mounted.recv::<ReferenceDenied>().await?;
                    }
                    stage = stepper.recv::<Loan<STAGE>>().await?;
                    continue;
                }
                let request = ResourceReceipt::retain(next.recv::<Expose>().await?);
                let args =
                    InstrumentRequest::<{ Expose::LOGICAL_LABEL }>::try_from(request.as_bytes())?;
                stage
                    .send::<SensorPermit<{ Expose::LOGICAL_LABEL }>>(&args)
                    .await?;
                let permit = stepper
                    .recv::<SensorPermit<{ Expose::LOGICAL_LABEL }>>()
                    .await?;
                let result = effects.apply_resources([request, permit.into()]).await?;
                let bytes = encode(&result)?;
                stepper.send::<Loan<STAGE>>(stage).await?;
                stepper.send::<Exposed>(&bytes.as_slice()).await?;
                stage = stepper.recv::<Loan<STAGE>>().await?;
            }
        };
        async {
            let mut monitor = rv.enter(session, &monitor_p)?;
            loop {
                let mut chamber = monitor.recv::<MountedWafer<PATTERN_WAFER>>().await?;
                loop {
                    let arguments = InstrumentRequest::<ETCH_ENDPOINT>::try_from(
                        chamber
                            .recv::<MonitorRequest<ETCH_ENDPOINT>>()
                            .await?
                            .as_bytes(),
                    )?;
                    chamber
                        .send::<MonitorRequest<ETCH_ENDPOINT>>(&arguments)
                        .await?;
                    let bytes = chamber
                        .recv::<MonitorReading<ETCH_ENDPOINT>>()
                        .await?
                        .to_vec();
                    if super::decode(&bytes)?["success"] == true {
                        chamber
                            .send::<EndpointPassed>(&ReviewReply::from_bytes(&bytes)?)
                            .await?;
                        monitor.send::<MountedWafer<PATTERN_WAFER>>(chamber).await?;
                        monitor
                            .send::<ClearedPattern>(&ReviewReply::from_bytes(&bytes)?)
                            .await?;
                        break;
                    }
                    chamber
                        .send::<EndpointFailed>(&ReviewReply::from_bytes(&bytes)?)
                        .await?;
                }
            }
        };
        async {
            let mut dose_monitor = rv.enter(session, &dose_monitor_p)?;
            loop {
                let mut stage = dose_monitor.offer().await?.recv::<Loan<STAGE>>().await?;
                loop {
                    let arguments = InstrumentRequest::<EXPOSURE_DOSE>::try_from(
                        stage
                            .recv::<MonitorRequest<EXPOSURE_DOSE>>()
                            .await?
                            .as_bytes(),
                    )?;
                    stage
                        .send::<MonitorRequest<EXPOSURE_DOSE>>(&arguments)
                        .await?;
                    let bytes = stage
                        .recv::<MonitorReading<EXPOSURE_DOSE>>()
                        .await?
                        .to_vec();
                    if super::decode(&bytes)?["success"] == true {
                        stage
                            .send::<DosePassed>(&ReviewReply::from_bytes(&bytes)?)
                            .await?;
                        dose_monitor.send::<Loan<STAGE>>(stage).await?;
                        break;
                    }
                    stage
                        .send::<DoseFailed>(&ReviewReply::from_bytes(&bytes)?)
                        .await?;
                }
            }
        };
        let mut chamber = rv.enter(session, &wafer_p)?;
        let mut plasma = rv.enter(session, &plasma_p)?;
        loop {
            let incoming = rie.offer().await?;
            if incoming.label() == ReferenceChecksClosed::LOGICAL_LABEL {
                let status = incoming.recv::<ReferenceChecksClosed>().await?;
                rie.send::<ReferenceChecksClosed>(&status).await?;
                continue;
            }
            if incoming.label() == Uniformity::LOGICAL_LABEL {
                let request = ResourceReceipt::retain(incoming.recv::<Uniformity>().await?);
                let args = InstrumentRequest::<ETCH_CHAMBER>::try_from(request.as_bytes())?;
                rie.send::<Uniformity>(&args).await?;
                let permission = rie.offer().await?;
                let result = if permission.label() == ChamberPermit::<ETCH_CHAMBER>::LOGICAL_LABEL {
                    let permit = permission.recv::<ChamberPermit<ETCH_CHAMBER>>().await?;
                    encode(&effects.apply_resources([request, permit.into()]).await?)?
                } else {
                    permission.recv::<OverlayMissing>().await?.to_vec()
                };
                rie.send::<EtchInspection>(&result.as_slice()).await?;
                continue;
            }
            if incoming.label() == EtcherClosed::LOGICAL_LABEL {
                let status = incoming.recv::<EtcherClosed>().await?;
                rie.send::<EtcherClosed>(&status).await?;
                rie.send::<EtcherStressClosed>(&status).await?;
                rie.send::<EtcherMonitoringClosed>(&status).await?;
                rie.send::<EtcherPowerClosed>(&status).await?;
                rie.send::<EtchReleaseClosed>(&status).await?;
                continue;
            }
            if incoming.label() == ReactiveEtch::LOGICAL_LABEL {
                let first = ResourceReceipt::retain(incoming.recv::<ReactiveEtch>().await?);
                rie.send::<ReactiveEtch>(&first.as_bytes().try_into()?)
                    .await?;
                let permit = rie.recv::<ChamberPermit<REACTIVE_ION_ETCH>>().await?;
                let result = effects.apply_resources([first, permit.into()]).await?;
                let bytes = encode(&result)?;
                if result["success"] != true {
                    rie.send::<EtchFailed>(&ReviewReply::from_bytes(&bytes)?)
                        .await?;
                    etcher.send::<EtchResult>(&bytes.as_slice()).await?;
                    continue;
                }
                etcher.send::<EtchResult>(&bytes.as_slice()).await?;
                rie.send::<MountedWafer<ETCH_RESIDENT>>(etcher).await?;
                etcher = rie.recv::<MountedWafer<ETCH_RESIDENT>>().await?;
                continue;
            }
            if incoming.label() == PatternEtch::LOGICAL_LABEL {
                let first = ResourceReceipt::retain(incoming.recv::<PatternEtch>().await?);
                let arguments = InstrumentRequest::<{ PatternEtch::LOGICAL_LABEL }>::try_from(
                    first.as_bytes(),
                )?;
                rie.send::<PatternEtch>(&arguments).await?;
                let sample = plasma.recv::<PatternEtch>().await?;
                let request = InstrumentRequest::<PATTERN_ETCH>::try_from(sample.as_bytes())?;
                rie.send::<PatternEtch>(&request).await?;
                let permit = rie.recv::<ChamberPermit<PATTERN_ETCH>>().await?;
                let result = effects.apply_resources([first, permit.into()]).await?;
                let bytes = encode(&result)?;
                if result["success"] == true {
                    let loaded = ReviewReply::from_bytes(&bytes)?;
                    plasma.send::<PatternLoaded>(&loaded).await?;
                    chamber.recv::<PatternLoaded>().await?;
                    operator
                        .send::<MountedWafer<PATTERN_WAFER>>(chamber)
                        .await?;
                    plasma.send::<PatternResult>(&bytes.as_slice()).await?;
                    chamber = operator.recv::<MountedWafer<PATTERN_WAFER>>().await?;
                } else {
                    let failure = ReviewReply::from_bytes(&bytes)?;
                    plasma.send::<PatternFailed>(&failure).await?;
                    chamber.recv::<PatternFailed>().await?;
                    rie.send::<PatternFailed>(&failure).await?;
                    plasma.send::<PatternResult>(&bytes.as_slice()).await?;
                }
                continue;
            }
            let mut stage = incoming.recv::<Loan<STAGE>>().await?;
            loop {
                let first = ResourceReceipt::retain(stage.recv::<Profile>().await?);
                let request = InstrumentRequest::<ETCH_PROFILE>::try_from(first.as_bytes())?;
                rie.send::<Profile>(&request).await?;
                let permit = rie.recv::<ChamberPermit<ETCH_PROFILE>>().await?;
                let result = effects.apply_resources([first, permit.into()]).await?;
                let bytes = encode(&result)?;
                if result["success"] == true {
                    let passed = ReviewReply::from_bytes(&bytes)?;
                    rie.send::<ProfilePassed>(&passed).await?;
                    stage.recv::<ProfilePassed>().await?;
                    rie.send::<ProfilePassed>(&passed).await?;
                    rie.send::<Loan<STAGE>>(stage).await?;
                    rie.send::<ProfileReading>(&bytes.as_slice()).await?;
                    break;
                }
                let failure = ReviewReply::from_bytes(&bytes)?;
                rie.send::<ProfileFailed>(&failure).await?;
                stage.recv::<ProfileFailed>().await?;
                rie.send::<ProfileFailed>(&failure).await?;
                rie.send::<ProfileReading>(&bytes.as_slice()).await?;
            }
        }
    };
    let result = hibana_runtime::race(hibana_runtime::race(trial, instruments), io.run(bus)).await;
    bus.checkpoint(SESSION, tap.checkpoint());
    io.finish(
        bus,
        result,
        Some("15M pattern fabrication, CVD growth, metrology and reporting"),
    )
    .await
}
