//! Cross-calibrated wafer fabrication in 15M.
use super::{ALIGNER, ALL_VALIDATED, Confirmation, ENGINEER, TERMINAL, WAFER};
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
    ETCH, ETCH_FILES, ETCH_INBOX, ETCH_RATE, ETCH_TERM, EtchFailed, EtchLoaded, EtchRateFailed,
    EtchRatePassed, EtchResult, FILM_STRESS, REACTIVE_ION_ETCH, ReactiveEtch,
};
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
type MountedEtch<'a> = g::Msg<96, hibana::Endpoint<'a, PATTERN_WAFER>>;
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
type PatternUnloaded = g::Msg<112, ()>;
type ReleaseFilm = g::Msg<105, InstrumentRequest<DEPOSITOR_ALIGNMENT>>;
type Stress = g::Msg<FILM_STRESS, InstrumentRequest<FILM_STRESS>>;
type StressReading<'a> = g::Msg<122, &'a [u8]>;
type StressPassed<'a> = g::Msg<123, ReviewReply<'a, true>>;
type StressFailed<'a> = g::Msg<124, ReviewReply<'a, false>>;
type EtchUnloaded = g::Msg<125, ()>;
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
type IntegrationExit = g::Msg<144, i32>;
const FAB_FILES: u8 = 49;
const ETCH_RESIDENT: u8 = 50;
const ETCH_MEASURE_FILE: u8 = 51;
const ETCH_MEASURE_FILES: u8 = 52;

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
        g::seq(g::send::<MONITOR, RIE, Loan<STAGE>>(), read_dose),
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
    let read_profile = g::send::<PATTERN_WAFER, LITHO_INBOX, ProfileReading>();
    let passed_profile = g::seq(
        g::send::<PATTERN_WAFER, STAGE, ProfilePassed>(),
        g::seq(
            g::send::<RIE, ETCH_POWER, ProfilePassed>(),
            g::seq(
                g::send::<PATTERN_WAFER, STEPPER, Loan<STAGE>>(),
                read_profile,
            ),
        ),
    );
    let failed_profile = g::seq(
        g::send::<PATTERN_WAFER, STAGE, ProfileFailed>(),
        g::seq(
            g::send::<RIE, ETCH_POWER, ProfileFailed>(),
            g::seq(read_profile, profile),
        ),
    );
    let exposure_permit = g::send::<STAGE, STEPPER, SensorPermit<{ Expose::LOGICAL_LABEL }>>();
    let alignment_permit = g::send::<STAGE, STEPPER, SensorPermit<DEPOSITOR_ALIGNMENT>>();
    let load = g::seq(
        g::par(
            g::send::<LITHO_INBOX, STEPPER, Expose>(),
            g::route(exposure_permit, g::seq(alignment_permit, exposure_permit)),
        ),
        g::send::<STEPPER, MONITOR, Loan<STAGE>>(),
    );
    let wafer = g::seq(
        load,
        g::par(
            g::send::<STEPPER, LITHO_INBOX, Exposed>(),
            g::seq(
                g::seq(
                    dose,
                    g::route(passed_dose, g::seq(failed_dose.roll(), passed_dose)),
                ),
                g::seq(
                    profile,
                    g::route(
                        passed_profile,
                        g::seq(failed_profile.roll(), passed_profile),
                    ),
                ),
            ),
        ),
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
            g::send::<RIE, ETCH_POWER, PatternLoaded>(),
            g::seq(
                g::send::<ETCH_OPERATOR, MONITOR, MountedEtch>(),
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
        g::send::<LITHO_INBOX, PATTERN_WAFER, MonitorRequest<ETCH_ENDPOINT>>(),
        g::seq(
            g::send::<PATTERN_WAFER, MONITOR_INPUT, MonitorRequest<ETCH_ENDPOINT>>(),
            g::send::<MONITOR_INPUT, PATTERN_WAFER, MonitorReading<ETCH_ENDPOINT>>(),
        ),
    );
    let reading = g::send::<MONITOR_INPUT, LITHO_INBOX, MonitorReading<ETCH_ENDPOINT>>();
    let cleared = g::seq(
        g::send::<PATTERN_WAFER, MONITOR_INPUT, EndpointPassed>(),
        g::seq(
            g::send::<MONITOR, ETCH_OPERATOR, MountedEtch>(),
            g::par(g::send::<RIE, ETCH_POWER, PatternUnloaded>(), reading),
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
        g::seq(
            g::send::<MONITOR, METROLOGY, ClearedPattern>(),
            g::send::<LITHO_INBOX, METROLOGY, ReleasePattern>(),
        ),
        g::seq(
            g::send::<METROLOGY, MEASURE_FILE, FabReady<LITHO_INBOX>>(),
            g::seq(measurement.roll(), report.roll()),
        ),
    );
    let fabrication = g::seq(
        wafer.roll(),
        g::seq(
            g::seq(pattern, g::route(loaded, g::seq(retry.roll(), loaded))),
            g::seq(
                g::seq(inspect, g::route(cleared, g::seq(recheck.roll(), cleared))),
                measured,
            ),
        ),
    )
    .roll();
    let load_etch = g::seq(
        g::send::<ETCH_INBOX, RIE, ReactiveEtch>(),
        g::seq(
            g::send::<RIE, ETCH_POWER, ReactiveEtch>(),
            g::send::<ETCH_POWER, RIE, ChamberPermit<REACTIVE_ION_ETCH>>(),
        ),
    );
    let etch_reply = g::send::<ETCH_RESIDENT, ETCH_INBOX, EtchResult>();
    let loaded_etch = g::seq(g::send::<RIE, ETCH_POWER, EtchLoaded>(), etch_reply);
    let retry_etch = g::seq(
        g::send::<RIE, ETCH_POWER, EtchFailed>(),
        g::seq(etch_reply, load_etch),
    );
    let etch_rate = g::seq(
        g::send::<ETCH_INBOX, ETCH_RESIDENT, MonitorRequest<ETCH_RATE>>(),
        g::seq(
            g::send::<ETCH_RESIDENT, MONITOR_INPUT, MonitorRequest<ETCH_RATE>>(),
            g::send::<MONITOR_INPUT, ETCH_RESIDENT, MonitorReading<ETCH_RATE>>(),
        ),
    );
    let rate_reply = g::send::<MONITOR_INPUT, ETCH_INBOX, MonitorReading<ETCH_RATE>>();
    let passed_etch_rate = g::seq(
        g::send::<ETCH_RESIDENT, MONITOR_INPUT, EtchRatePassed>(),
        rate_reply,
    );
    let retry_etch_rate = g::seq(
        g::send::<ETCH_RESIDENT, MONITOR_INPUT, EtchRateFailed>(),
        g::seq(rate_reply, etch_rate),
    );
    let stress = g::seq(
        g::send::<ETCH_INBOX, ETCH_RESIDENT, Stress>(),
        g::seq(
            g::send::<ETCH_RESIDENT, CVD_STAGE, Stress>(),
            g::send::<CVD_STAGE, ETCH_RESIDENT, ChamberPermit<FILM_STRESS>>(),
        ),
    );
    let stress_reply = g::send::<ETCH_RESIDENT, ETCH_INBOX, StressReading>();
    let passed_stress = g::seq(
        g::send::<ETCH_RESIDENT, CVD_STAGE, StressPassed>(),
        g::seq(
            g::send::<RIE, ETCH_POWER, EtchUnloaded>(),
            g::seq(
                g::send::<ETCH_RESIDENT, METROLOGY, EtchCalibrated>(),
                stress_reply,
            ),
        ),
    );
    let retry_stress = g::seq(
        g::send::<ETCH_RESIDENT, CVD_STAGE, StressFailed>(),
        g::seq(stress_reply, stress),
    );
    let etcher_closed = g::seq(
        g::send::<ETCH_INBOX, RIE, EtcherClosed>(),
        g::par(
            g::send::<RIE, CVD_STAGE, EtcherStressClosed>(),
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
    let reactive_etch = g::seq(
        g::seq(
            load_etch,
            g::route(loaded_etch, g::seq(retry_etch.roll(), loaded_etch)),
        ),
        g::seq(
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
        ),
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
    let released = g::par(
        g::send::<CVD_STAGE, STEPPER, Exit>(),
        g::send::<PROBE, MONITOR_INPUT, FileExit>(),
    );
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
    let publication = g::seq(
        g::send::<CONTROL_FILE, METROLOGY, Confirmation<ALL_VALIDATED>>(),
        g::send::<METROLOGY, CONTROL_FILE, PublicationResult>(),
    );
    let finish_validation = g::seq(
        g::send::<CONTROL_FILE, METROLOGY, ValidationExit>(),
        g::send::<METROLOGY, MONITOR_INPUT, ValidationClosed>(),
    );
    let validate = g::route(
        g::seq(
            validation.roll(),
            g::route(
                g::seq(publication.roll(), finish_validation),
                finish_validation,
            ),
        ),
        finish_validation,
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
    let read_validation = g::route(
        g::seq(
            g::seq(
                g::send::<WAFER, METROLOGY, ReadValidation>(),
                g::send::<METROLOGY, WAFER, Validated>(),
            )
            .roll(),
            exit_integration,
        ),
        exit_integration,
    );
    let close = g::seq(
        exit,
        g::par(
            g::seq(
                g::send::<CVD_STAGE, METROLOGY, FilmClosed>(),
                g::seq(film, g::seq(film_closed, film_done)),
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
        g::seq(alignment_reading, g::route(film_ready, close)),
    );
    let failed_alignment = g::seq(
        g::send::<STEPPER, CVD_STAGE, AlignmentFailed>(),
        g::send::<STEPPER, DEP_INBOX, AlignmentReading>(),
    );
    let alignment = g::seq(
        alignment_request,
        g::route(passed_alignment, g::seq(failed_alignment, close)),
    );
    let unload = g::route(alignment, close);
    let measurements = g::route(g::seq(stable_rate.roll(), unload), close);
    let deposition = g::par(
        metadata,
        g::route(
            g::seq(
                g::send::<DEP_INBOX, CVD_STAGE, Growth>(),
                g::par(g::send::<CVD_STAGE, DEP_INBOX, Grown>(), measurements),
            ),
            close,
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
    let source = g::seq(
        g::par(
            g::par(
                g::send::<LITHO_FILES, FAB_FILES, Loan<LITHO_INBOX>>(),
                g::par(
                    g::send::<DEP_FILES, FAB_FILES, Loan<DEP_INBOX>>(),
                    g::send::<ETCH_FILES, ETCH, Loan<ETCH_INBOX>>(),
                ),
            ),
            g::par(
                g::seq(
                    g::send::<MEASURE_FILES, MEASURER, Loan<MEASURE_FILE>>(),
                    g::send::<ETCH_MEASURE_FILES, MEASURER, Loan<ETCH_MEASURE_FILE>>(),
                ),
                g::par(
                    g::send::<CONTROL_FILES, CONTROL, Loan<CONTROL_FILE>>(),
                    g::send::<ALIGNER, ENGINEER, Loan<WAFER>>(),
                ),
            ),
        ),
        g::par(
            g::par(
                g::par(fabrication, deposition),
                g::par(etcher, g::par(reports, g::par(validate, read_validation))),
            ),
            g::par(
                g::par(
                    recipient_io::<LITHO, LITHO_INBOX, LITHO_FILES, LITHO_TERM>(),
                    g::seq(
                        private_io::<DEP, DEP_TERM>(),
                        g::send::<DEP, DEP_TERM, Exit>(),
                    ),
                ),
                g::par(
                    g::par(
                        g::par(etcher_io, etch_measure_io),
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
        g::seq(
            g::send::<ETCH_POWER, ETCH_OPERATOR, Loan<RIE>>(),
            g::send::<ETCH_POWER, ETCH_OPERATOR, Loan<ETCH_RESIDENT>>(),
        ),
        source,
    );
    g::seq(
        g::seq(
            g::send::<SENSOR, CVD_STAGE, Loan<PROBE>>(),
            g::send::<SENSOR, MONITOR_INPUT, Loan<METER>>(),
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
pub(super) async fn run(path: &str) -> ShellResult<()> {
    let source = source();
    let input_p = project::<MONITOR_INPUT>(&source);
    let probe_p = project::<PROBE>(&source);
    let meter_p = project::<METER>(&source);
    let sensor_p = project::<SENSOR>(&source);
    let fab_files_p = project::<FAB_FILES>(&source);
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
    let monitor_p = project::<MONITOR>(&source);
    let wafer_p = project::<PATTERN_WAFER>(&source);
    let operator_p = project::<ETCH_OPERATOR>(&source);
    let plasma_p = project::<PLASMA_INPUT>(&source);
    let power_p = project::<ETCH_POWER>(&source);
    let rie_p = project::<RIE>(&source);
    let etcher_p = project::<ETCH>(&source);
    let etch_file_p = project::<ETCH_INBOX>(&source);
    let etch_metadata_p = project::<ETCH_FILES>(&source);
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
    const SESSION: u32 = 151;
    let roles = [
        ("FAB_FILES", FAB_FILES),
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
        ("MONITOR", MONITOR),
        ("PATTERN_WAFER", PATTERN_WAFER),
        ("ETCH_OPERATOR", ETCH_OPERATOR),
        ("PLASMA_INPUT", PLASMA_INPUT),
        ("ETCH_POWER", ETCH_POWER),
        ("RIE", RIE),
        ("ETCH", ETCH),
        ("ETCH_INBOX", ETCH_INBOX),
        ("ETCH_FILES", ETCH_FILES),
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
        ("PatternFailed", PatternFailed::LOGICAL_LABEL),
        ("PatternUnloaded", PatternUnloaded::LOGICAL_LABEL),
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
        ("EtchLoaded", EtchLoaded::LOGICAL_LABEL),
        ("EtchFailed", EtchFailed::LOGICAL_LABEL),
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
        ("ReadValidation", ReadValidation::LOGICAL_LABEL),
        ("Validated", Validated::LOGICAL_LABEL),
    ]
    .into_iter()
    .collect::<std::collections::BTreeMap<_, _>>();
    let programs = [
        rows(&fab_files_p),
        rows(&vm_p),
        rows(&file_p),
        rows(&meta_p),
        rows(&term_p),
        rows(&stepper_p),
        rows(&stage_p),
        rows(&monitor_p),
        rows(&wafer_p),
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
            (session, DEP_INBOX),
            (session, ETCH_INBOX),
            (session, ETCH_RESIDENT),
            (session, METER),
            (session, PROBE),
            (session, STAGE),
            (session, PATTERN_WAFER),
            (session, RIE),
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

    let files = [
        (b"service/run_stepper_exposure".as_slice(), 4u8),
        (b"service/check_monitoring/exposure_dose", 5),
        (b"service/run_etch_process/read_etch_profile_sensors", 6),
        (b"service/run_etch_process/pattern_transfer_etch", 7),
        (b"service/check_monitoring/etch_endpoint", 8),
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
    let files = [files[0], files[1], files[2], files[3], files[4], ready];
    let deposition_files = [
        (b"service/run_deposition".as_slice(), 4u8),
        (b"service/check_monitoring/deposition_rate", 5),
        (b"service/run_stepper_exposure", 6),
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
    ];
    let [etch_load, etch_rate, stress] = [
        (b"service/run_etch_process".as_slice(), 4u8),
        (b"service/check_monitoring/etch_rate", 5),
        (b"service/run_deposition/read_film_stress_sensors", 6),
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
    let integration_files = [ChoreoFsObject::read_write(
        b"service/all_validated",
        ObjectId(4),
        FdSpec::new(4, 66),
        b"",
        FdBinding {
            read: Some(FdReadRow::Base),
            write: Some(FdWriteRow::Object),
            readdir: None,
        },
    )];
    let trial = async {
        let mut etcher = rv.enter(session, &etcher_p)?;
        let mut etch_metadata = rv.enter(session, &etch_metadata_p)?;
        let etch_file = rv.enter(session, &etch_file_p)?;
        let mut etch_terminal = rv.enter(session, &etch_term_p)?;
        async { localside::file_metadata::run(&mut etch_metadata, etch_file, etcher_files).await };
        async {
            localside::private_io::run(
                &mut etch_terminal,
                PrivateFs::new(etch_shell, bus, &etcher_files),
            )
            .await
        };
        async {
            let inbox = etcher.recv::<Loan<ETCH_INBOX>>().await?;
            let [
                mut load,
                mut loaded,
                mut rate,
                mut reading,
                mut stress,
                mut stressed,
                mut ready,
            ] = [(); 7].map(|_| vec![0; GUEST_MEMORY_BYTES]);
            let file = ChoreoFsFile::new(etcher_files[0], inbox)
                .write_as::<ReactiveEtch>(&mut load)
                .read_as::<EtchResult>(&mut loaded)
                .file(etcher_files[1])?
                .write_as::<MonitorRequest<ETCH_RATE>>(&mut rate)
                .read_as::<MonitorReading<ETCH_RATE>>(&mut reading)
                .file(etcher_files[2])?
                .write_as::<Stress>(&mut stress)
                .read_as::<StressReading>(&mut stressed)
                .file(etcher_files[3])?
                .write_as::<ReleaseEtch>(&mut ready);
            let mounts = ChoreoFsFiles::new(etcher).file(file)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&module, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run().await?;
            let status = exit.status() as i32;
            let (mut vm, (file, ())) = mounts.into_parts();
            let mut inbox = file.into_endpoint();
            inbox.send::<EtcherClosed>(&status).await?;
            inbox.send::<FileExit>(&status).await?;
            vm.send::<Exit>(&status).await?;
            Ok::<(), ShellError>(())
        };
        let mut fab_files = rv.enter(session, &fab_files_p)?;
        let [mut photo_mount, mut cvd_mount] = fab_files.par()?;
        let vm = rv.enter(session, &vm_p)?;
        let mut metadata = rv.enter(session, &meta_p)?;
        let file = rv.enter(session, &file_p)?;
        let mut terminal = rv.enter(session, &term_p)?;
        async {
            let inbox = photo_mount.recv::<Loan<LITHO_INBOX>>().await?;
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
            ] = [(); 11].map(|_| vec![0; GUEST_MEMORY_BYTES]);
            let file = ChoreoFsFile::new(files[0], inbox)
                .write_as::<Expose>(&mut load)
                .read_as::<Exposed>(&mut loaded)
                .file(files[1])?
                .write_as::<MonitorRequest<EXPOSURE_DOSE>>(&mut dose)
                .read_as::<MonitorReading<EXPOSURE_DOSE>>(&mut dosed)
                .file(files[2])?
                .write_as::<Profile>(&mut profile)
                .read_as::<ProfileReading>(&mut profiled)
                .file(files[3])?
                .write_as::<PatternEtch>(&mut pattern)
                .read_as::<PatternResult>(&mut patterned)
                .file(files[4])?
                .write_as::<MonitorRequest<ETCH_ENDPOINT>>(&mut inspection)
                .read_as::<MonitorReading<ETCH_ENDPOINT>>(&mut inspected)
                .file(files[5])?
                .write_as::<ReleasePattern>(&mut ready);
            let mounts = ChoreoFsFiles::new(vm).file(file)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&module, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run().await?;
            let status = exit.status() as i32;
            let (mut vm, (file, ())) = mounts.into_parts();
            file.into_endpoint().send::<FileExit>(&status).await?;
            vm.send::<Exit>(&status).await?;
            Ok::<(), ShellError>(())
        };
        async { localside::file_metadata::run(&mut metadata, file, files).await };
        async {
            localside::private_io::run(&mut terminal, PrivateFs::new(shell, bus, &files)).await
        };
        let depositor = rv.enter(session, &dep_p)?;
        let mut dep_term = rv.enter(session, &dep_term_p)?;
        let mut meta = rv.enter(session, &dep_meta_p)?;
        let inlet = rv.enter(session, &dep_file_p)?;
        async { localside::file_metadata::run(&mut meta, inlet, deposition_files).await };
        async {
            localside::private_io::run(
                &mut dep_term,
                PrivateFs::new(dep_shell, bus, &deposition_files),
            )
            .await
        };
        async {
            let inbox = cvd_mount.recv::<Loan<DEP_INBOX>>().await?;
            let [
                mut request,
                mut result,
                mut sample,
                mut reading,
                mut alignment,
                mut aligned,
                mut release,
            ] = [(); 7].map(|_| vec![0; GUEST_MEMORY_BYTES]);
            let file = ChoreoFsFile::new(deposition_files[0], inbox)
                .write_as::<Growth>(&mut request)
                .read_as::<Grown>(&mut result)
                .file(deposition_files[1])?
                .write_as::<Rate>(&mut sample)
                .read_as::<RateResult>(&mut reading)
                .file(deposition_files[2])?
                .write_as::<ReadAlignment>(&mut alignment)
                .read_as::<AlignmentReading>(&mut aligned)
                .file(deposition_files[3])?
                .write_as::<ReleaseFilm>(&mut release);
            let mounts = ChoreoFsFiles::new(depositor).file(file)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&module, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run().await?;
            let status = exit.status() as i32;
            let (mut depositor, (file, ())) = mounts.into_parts();
            let mut inlet = file.into_endpoint();
            inlet.send::<FileExit>(&status).await?;
            inlet.send::<Exit>(&status).await?;
            depositor.send::<Exit>(&status).await?;
            Ok::<(), ShellError>(())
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
            let last = inbox.offer().await?;
            let film_status = if last.label() == FilmNotice::LOGICAL_LABEL {
                last.recv::<FilmNotice>().await?;
                inbox.recv::<FilmClosed>().await?
            } else {
                last.recv::<FilmClosed>().await?
            };
            if film_status != 0 {
                return Err(ShellError::message(format!(
                    "film producer exited with {film_status}"
                )));
            }
            inbox.send::<FilmDone>(&status).await?;
            Ok::<(), ShellError>(())
        };
        let mut controller = rv.enter(session, &controller_p)?;
        let mut meta = rv.enter(session, &control_meta_p)?;
        let file = rv.enter(session, &control_file_p)?;
        let mut term = rv.enter(session, &control_term_p)?;
        async { localside::file_metadata::run(&mut meta, file, report_files).await };
        async {
            localside::private_io::run(&mut term, PrivateFs::new(control_shell, bus, &report_files))
                .await
        };
        async {
            let inbox = controller.recv::<Loan<CONTROL_FILE>>().await?;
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
            let file = ChoreoFsFile::new(report_files[0], inbox)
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
            inbox.send::<ValidationExit>(&status).await?;
            inbox.send::<FileExit>(&status).await?;
            controller.send::<Exit>(&status).await?;
            Ok::<(), ShellError>(())
        };
        let mut engineer = rv.enter(session, &integration_p)?;
        let mut meta = rv.enter(session, &integration_meta_p)?;
        let file = rv.enter(session, &integration_file_p)?;
        let mut term = rv.enter(session, &integration_term_p)?;
        async { localside::file_metadata::run(&mut meta, file, integration_files).await };
        async {
            localside::private_io::run(
                &mut term,
                PrivateFs::new(integration_shell, bus, &integration_files),
            )
            .await
        };
        async {
            let inbox = engineer.recv::<Loan<WAFER>>().await?;
            let [mut inquiry, mut validated] = [(); 2].map(|_| vec![0; GUEST_MEMORY_BYTES]);
            let file = ChoreoFsFile::new(integration_files[0], inbox)
                .write_as::<ReadValidation>(&mut inquiry)
                .read_as::<Validated>(&mut validated);
            let mounts = ChoreoFsFiles::new(engineer).file(file)?;
            let mut memory = vec![0; GUEST_MEMORY_BYTES];
            let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
            let guest = storage.init(&module, GuestMemory::new(&mut memory), mounts)?;
            let (exit, mounts) = guest.run().await?;
            let status = exit.status() as i32;
            let (mut engineer, (file, ())) = mounts.into_parts();
            let mut inbox = file.into_endpoint();
            inbox.send::<IntegrationExit>(&status).await?;
            inbox.send::<FileExit>(&status).await?;
            engineer.send::<Exit>(&status).await?;
            Ok::<(), ShellError>(())
        };
        Ok::<(), ShellError>(())
    };
    let instruments = async {
        async {
            let mut power = rv.enter(session, &power_p)?;
            power.send::<Loan<RIE>>(rv.enter(session, &rie_p)?).await?;
            power
                .send::<Loan<ETCH_RESIDENT>>(rv.enter(session, &etch_resident_p)?)
                .await?;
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
                        if result.label() == PatternLoaded::LOGICAL_LABEL {
                            result.recv::<PatternLoaded>().await?;
                            power.recv::<PatternUnloaded>().await?;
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
                        if result.label() == EtchLoaded::LOGICAL_LABEL {
                            result.recv::<EtchLoaded>().await?;
                            power.recv::<EtchUnloaded>().await?;
                        } else {
                            result.recv::<EtchFailed>().await?;
                        }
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
            let mut stage = rv.enter(session, &cvd_p)?;
            let mut meter = stage.recv::<Loan<PROBE>>().await?;
            let [mut deposition, mut stress] = stage.par()?;
            async {
                let stage = &mut deposition;
                let status = loop {
                    let next = stage.offer().await?;
                    if next.label() == Exit::LOGICAL_LABEL {
                        let status = next.recv::<Exit>().await?;
                        stage.send::<FilmClosed>(&status).await?;
                        break status;
                    }
                    if next.label() == Growth::LOGICAL_LABEL {
                        let result = effects.apply(next.recv::<Growth>().await?).await?;
                        stage.send::<Grown>(&encode(&result)?.as_slice()).await?;
                        continue;
                    }
                    if next.label() == ReadAlignment::LOGICAL_LABEL {
                        let args = InstrumentRequest::<DEPOSITOR_ALIGNMENT>::try_from(
                            next.recv::<ReadAlignment>().await?.as_bytes(),
                        )?;
                        stage.send::<ReadAlignment>(&args).await?;
                        let outcome = stage.offer().await?;
                        if outcome.label() == AlignmentFailed::LOGICAL_LABEL {
                            outcome.recv::<AlignmentFailed>().await?;
                            continue;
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
                        continue;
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
                    stage.send::<Exit>(&status).await?;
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
                    ValidationExit::LOGICAL_LABEL => {
                        let status = next.recv::<ValidationExit>().await?;
                        metrology.send::<ValidationClosed>(&status).await?;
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
                                .send::<PublicationResult>(&validated.as_slice())
                                .await?;
                        } else {
                            let failure = encode(&json!({"success": false,
                                "message": "the current successful cross-reference result is required"}))?;
                            metrology
                                .send::<PublicationResult>(&failure.as_slice())
                                .await?;
                        }
                    }
                    ReadValidation::LOGICAL_LABEL => {
                        next.recv::<ReadValidation>().await?;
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
                        if published {
                            metrology.send::<Validated>(&validated.as_slice()).await?;
                        } else {
                            let failure = encode(&json!({"success": false,
                                "message": "no current published validation"}))?;
                            metrology.send::<Validated>(&failure.as_slice()).await?;
                        }
                    }
                    IntegrationExit::LOGICAL_LABEL => {
                        next.recv::<IntegrationExit>().await?;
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
                let incoming = monitor.offer().await?;
                if incoming.label() == MountedEtch::LOGICAL_LABEL {
                    let mut chamber = incoming.recv::<MountedEtch>().await?;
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
                            monitor.send::<MountedEtch>(chamber).await?;

                            monitor
                                .send::<ClearedPattern>(&ReviewReply::from_bytes(&bytes)?)
                                .await?;
                            break;
                        }
                        chamber
                            .send::<EndpointFailed>(&ReviewReply::from_bytes(&bytes)?)
                            .await?;
                    }
                    continue;
                }
                let mut stage = incoming.recv::<Loan<STAGE>>().await?;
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
                        monitor.send::<Loan<STAGE>>(stage).await?;
                        break;
                    }
                    stage
                        .send::<DoseFailed>(&ReviewReply::from_bytes(&bytes)?)
                        .await?;
                }
            }
        };
        let mut operator = rv.enter(session, &operator_p)?;
        let mut chamber = rv.enter(session, &wafer_p)?;
        let mut plasma = rv.enter(session, &plasma_p)?;
        let mut rie = operator.recv::<Loan<RIE>>().await?;
        let mut etcher = operator.recv::<Loan<ETCH_RESIDENT>>().await?;
        loop {
            let incoming = rie.offer().await?;
            if incoming.label() == EtcherClosed::LOGICAL_LABEL {
                let status = incoming.recv::<EtcherClosed>().await?;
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
                rie.send::<EtchLoaded>(&ReviewReply::from_bytes(&bytes)?)
                    .await?;
                etcher.send::<EtchResult>(&bytes.as_slice()).await?;
                loop {
                    let rate = etcher
                        .recv::<MonitorRequest<ETCH_RATE>>()
                        .await?
                        .as_bytes()
                        .try_into()?;
                    etcher.send::<MonitorRequest<ETCH_RATE>>(&rate).await?;
                    let measured = etcher.recv::<MonitorReading<ETCH_RATE>>().await?.to_vec();
                    if super::decode(&measured)?["success"] == true {
                        etcher
                            .send::<EtchRatePassed>(&ReviewReply::from_bytes(&measured)?)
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
                    let result = effects.apply_resources([first, permit.into()]).await?;
                    let bytes = encode(&result)?;
                    if result["success"] == true {
                        etcher
                            .send::<StressPassed>(&ReviewReply::from_bytes(&bytes)?)
                            .await?;
                        rie.send::<EtchUnloaded>(&()).await?;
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
                    rie.send::<PatternLoaded>(&loaded).await?;
                    operator.send::<MountedEtch>(chamber).await?;
                    plasma.send::<PatternResult>(&bytes.as_slice()).await?;
                    chamber = operator.recv::<MountedEtch>().await?;
                    rie.send::<PatternUnloaded>(&()).await?;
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
                    chamber.send::<ProfilePassed>(&passed).await?;
                    stage.recv::<ProfilePassed>().await?;
                    rie.send::<ProfilePassed>(&passed).await?;
                    chamber.send::<Loan<STAGE>>(stage).await?;
                    chamber.send::<ProfileReading>(&bytes.as_slice()).await?;
                    break;
                }
                let failure = ReviewReply::from_bytes(&bytes)?;
                chamber.send::<ProfileFailed>(&failure).await?;
                stage.recv::<ProfileFailed>().await?;
                rie.send::<ProfileFailed>(&failure).await?;
                chamber.send::<ProfileReading>(&bytes.as_slice()).await?;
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
