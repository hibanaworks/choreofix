//! Assembly draft for the E/P and shared Stage source.
//!
//! Assembly draft based on full-retry projected candidate15. This is not yet
//! wired into medium::source; see app15m/INTEGRATION_PLAN.md and the exact native
//! custody evidence. All helpers below construct source or validate actual data;
//! no localside protocol wrappers are introduced.

use super::*;

pub(super) const ACTUAL_EXPOSURE_CALIBRATION: u16 = 1526;

fn exposure_prefix() -> impl Projectable + Copy {
    g::seq(
        g::send::<LITHO_INBOX, STEPPER, Expose>(),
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
        ),
    )
}

fn exposure_after_prefix() -> impl Projectable + Copy {
    let dose = g::seq(
        g::send::<DOSE_RESULT_FILE, STAGE, MonitorRequest<EXPOSURE_DOSE>>(),
        g::seq(
            g::send::<STAGE, MONITOR_INPUT, MonitorRequest<EXPOSURE_DOSE>>(),
            g::send::<MONITOR_INPUT, STAGE, DoseCompletion>(),
        ),
    );
    let passed_dose = g::send::<STAGE, STEPPER, DosePassed>();
    let profile_stage = g::send::<DOSE_MONITOR, RIE, Loan<STAGE>>();
    let failed_dose = g::seq(g::send::<STAGE, STEPPER, DoseFailed>(), dose);
    let profile = g::seq(
        g::send::<PROFILE_RESULT_FILE, STAGE, Profile>(),
        g::seq(
            g::send::<RIE, ETCH_POWER, Profile>(),
            g::send::<ETCH_POWER, RIE, ChamberPermit<ETCH_PROFILE>>(),
        ),
    );
    let passed_profile = g::seq(
        g::send::<RIE, STAGE, ProfilePassed>(),
        g::seq(
            g::send::<RIE, ETCH_POWER, ProfilePassed>(),
            g::send::<RIE, DOSE_MONITOR, Loan<STAGE>>(),
        ),
    );
    let failed_profile = g::seq(
        g::send::<RIE, STAGE, ProfileFailed>(),
        g::seq(g::send::<RIE, ETCH_POWER, ProfileFailed>(), profile),
    );
    let dose_ready = g::seq(
        g::send::<MONITOR_INPUT, STAGE, DoseCompletion>(),
        g::route(passed_dose, g::seq(failed_dose.roll(), passed_dose)),
    );
    let profile_ready = g::seq(
        profile,
        g::route(
            passed_profile,
            g::seq(failed_profile.roll(), passed_profile),
        ),
    );
    let profile_material = g::seq(
        g::send::<RIE, DOSE_MONITOR, ProfileCompletion>(),
        g::seq(
            g::send::<DOSE_MONITOR, STEPPER, ProfileCompletion>(),
            g::seq(
                g::send::<STEPPER, DOSE_MONITOR, ExposureCompletion>(),
                g::par(
                    g::send::<DOSE_MONITOR, STEPPER, Loan<STAGE>>(),
                    g::send::<DOSE_MONITOR, RIE, ExposureCompletion>(),
                ),
            ),
        ),
    );
    let profile = g::seq(profile_ready, profile_material);
    g::seq(dose_ready, g::seq(profile_stage, profile))
}


pub(super) fn exposure_cycle() -> impl Projectable + Copy {
    g::seq(exposure_prefix(), exposure_after_prefix())
}

pub(super) fn pattern_input() -> impl Projectable + Copy {
    g::seq(
        g::send::<PHOTO_FINISH_FILE, RIE, PatternEtch>(),
        g::seq(
            g::send::<RIE, PLASMA_INPUT, PatternEtch>(),
            g::seq(
                g::send::<RIE, ETCH_POWER, PatternEtch>(),
                g::send::<ETCH_POWER, RIE, ChamberPermit<PATTERN_ETCH>>(),
            ),
        ),
    )
}

/// Actual input termination is separate from closing the shared Stage service.
/// The application must join both real E and A input lifetimes before sending
/// the service closure below; an E guest's Exit alone does not end legal A.
pub(super) fn exposure_pattern_input_closed() -> impl Projectable + Copy {
    g::seq(
        g::send::<LITHO_INBOX, STEPPER, Exit>(),
        g::send::<PHOTO_FINISH_FILE, RIE, PatternInputClosed>(),
    )
}

pub(super) fn exposure_producers_closed() -> impl Projectable + Copy {
    g::par(
        g::send::<STEPPER, EXPOSURE_RESULT_DATA, ExposureResultClosed>(),
        g::seq(
            g::send::<STEPPER, DOSE_MONITOR, Exit>(),
            g::par(
                g::send::<DOSE_MONITOR, MONITOR_INPUT, DoseResultClosed>(),
                g::send::<DOSE_MONITOR, RIE, ProfileResultClosed>(),
            ),
        ),
    )
}

pub(super) fn exposure_publication() -> impl Projectable + Copy {
    let exposed_eof = g::send::<EXPOSURE_RESULT_DATA, LITHO_INBOX, ExposureResultClosed>();
    let dose_eof = g::send::<MONITOR_INPUT, DOSE_RESULT_DATA, DoseResultClosed>();
    let profile_eof = g::send::<RIE, PROFILE_RESULT_DATA, ProfileResultClosed>();
    g::par(
        g::route(
            g::seq(
                g::send::<EXPOSURE_RESULT_DATA, LITHO_INBOX, Exposed>().roll(),
                exposed_eof,
            ),
            exposed_eof,
        ),
        g::par(
            g::route(
                g::seq(
                    g::send::<MONITOR_INPUT, DOSE_RESULT_DATA, MonitorReading<EXPOSURE_DOSE>>()
                        .roll(),
                    dose_eof,
                ),
                dose_eof,
            ),
            g::route(
                g::seq(
                    g::send::<RIE, PROFILE_RESULT_DATA, ProfileReading>().roll(),
                    profile_eof,
                ),
                profile_eof,
            ),
        ),
    )
}

pub(super) fn pattern_publication() -> impl Projectable + Copy {
    let closed = g::send::<PLASMA_INPUT, PHOTO_FINISH_FILE, PatternResultClosed>();
    g::route(
        g::seq(
            g::send::<PLASMA_INPUT, PHOTO_FINISH_FILE, PatternResult>().roll(),
            closed,
        ),
        closed,
    )
}

pub(super) fn calibrated_exposure_pattern() -> impl Projectable + Copy {
    let exposure = exposure_cycle();
    g::route(g::route(exposure, pattern_input()), exposure).resolve::<ACTUAL_EXPOSURE_CALIBRATION>()
}

/// Pure source construction. The caller's real next request is the zero-E path;
/// no permission message, progress datum or new roll semantics is introduced.
pub(super) fn optional_stage_before(next: impl Projectable + Copy) -> impl Projectable + Copy {
    g::route(g::seq(calibrated_exposure_pattern().roll(), next), next)
}

/// The caller supplies the actual G/Rate/A input arm, including the accepted
/// Rate -> forwarded A request edge and actual Stage return. GrowthCompletion
/// and public G/A results retain independent producer streams outside this arm.
/// The optional-stage factor still requires the documented strict native cuts.
pub(super) fn shared_fabrication_input(
    deposition: impl Projectable + Copy,
) -> impl Projectable + Copy {
    g::route(calibrated_exposure_pattern(), deposition)
}

/// The existing live STEP6 service receives and forwards the real A request
/// before moving its own affine value. The actual holder53 belongs to FAB49.
/// STEP6 retires before Stage8 leaves67 and resumes after Stage8 has returned.
/// The typed actual outcome follows both returns.
pub(super) fn alignment_transaction() -> impl Projectable + Copy {
    g::seq(
        g::send::<CVD_STAGE, STEPPER, ReadAlignment>(),
        g::seq(
            g::send::<STEPPER, DOSE_MONITOR, ReadAlignment>(),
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
                                g::route(
                                    g::send::<DOSE_MONITOR, CVD_STAGE, AlignmentPassed>(),
                                    g::send::<DOSE_MONITOR, CVD_STAGE, AlignmentFailed>(),
                                ),
                            ),
                        ),
                    ),
                ),
            ),
        ),
    )
}

pub(super) fn pattern_outcomes() -> impl Projectable + Copy {
    let loaded = g::seq(
        g::send::<RIE, PLASMA_INPUT, PatternLoaded>(),
        g::seq(
            g::send::<RIE, ETCH_POWER, MountedWafer<PATTERN_WAFER>>(),
            g::send::<ETCH_POWER, MONITOR, MountedWafer<PATTERN_WAFER>>(),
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
    let inspection = g::seq(
        g::send::<PATTERN_CHECK, PATTERN_WAFER, MonitorRequest<ETCH_ENDPOINT>>(),
        g::seq(
            g::send::<PATTERN_WAFER, MONITOR_INPUT, MonitorRequest<ETCH_ENDPOINT>>(),
            g::send::<MONITOR_INPUT, PATTERN_WAFER, MonitorReading<ETCH_ENDPOINT>>(),
        ),
    );
    let reading = g::send::<MONITOR_INPUT, PATTERN_CHECK, MonitorReading<ETCH_ENDPOINT>>();
    let passed = g::seq(
        g::send::<PATTERN_WAFER, MONITOR_INPUT, EndpointPassed>(),
        g::seq(
            g::send::<MONITOR, ETCH_POWER, MountedWafer<PATTERN_WAFER>>(),
            g::par(
                g::send::<ETCH_POWER, RIE, MountedWafer<PATTERN_WAFER>>(),
                reading,
            ),
        ),
    );
    let retry = g::seq(
        g::send::<PATTERN_WAFER, MONITOR_INPUT, EndpointFailed>(),
        g::seq(reading, inspection),
    );
    let inspected = g::seq(
        inspection,
        g::seq(
            g::route(passed, g::seq(retry.roll(), passed)),
            g::send::<MONITOR, PHOTO_FINISH_DATA, ClearedPattern>(),
        ),
    );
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
        g::route(
            g::seq(g::route(g::seq(loaded, inspected), failed).roll(), closed),
            closed,
        ),
        g::send::<RIE, ETCH_OPERATOR, Loan<PATTERN_WAFER>>(),
    )
}

pub(super) fn actual_exposure_calibration(
    actual: &core::cell::Cell<Option<(serde_json::Value, serde_json::Value)>>,
) -> Result<hibana::runtime::resolver::DecisionArm, hibana::runtime::resolver::ResolverError> {
    use hibana::runtime::resolver::{DecisionArm, ResolverError};
    let received = actual.take();
    let decision = match received.as_ref() {
        None => Ok(DecisionArm::Right),
        Some((completed, calibration)) => validate_calibrated_exposure(calibration, completed)
            .map(|()| DecisionArm::Left)
            .map_err(|_| ResolverError::reject()),
    };
    actual.set(received);
    decision
}
