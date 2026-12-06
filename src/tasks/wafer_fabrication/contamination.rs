//! 15H fabrication and contamination through the six participants' WASI files.
use super::*;
use super::{
    ALL_VALIDATED, CONTROL, CONTROL_FILE, CONTROL_FILES, CONTROL_TERM, Confirmation, DEP,
    DEP_FILES, DEP_INBOX, DEP_TERM, ETCH_FILES, ETCH_INBOX, ETCH_OPERATOR, ETCH_POWER, ETCH_TERM,
    GUEST_MEMORY_BYTES, GuestMemory, HibanaWasiGuestStorage, LITHO, LITHO_FILES, LITHO_INBOX,
    LITHO_TERM, Loan, MEASURE_FILE, MEASURE_FILES, MEASURE_TERM, MEASURER, METER, MONITOR_STATION,
    PrivateFs, RIE, SessionId, SessionKitStorage, ShellError, ShellResult, TERMINAL, encode,
    file_metadata, localside, private_io, project,
};
use choreofix::imp::projection::rows;
use choreofix::shell::{
    global::{Exit, FileExit},
    imp::{
        bus::Bus,
        file_data::FileData,
        review_reply::ReviewReply,
        service::{ReceivedEffects, ResourceEffects, ResourceReceipt},
    },
};
use hibana::{g::Message, runtime::program::Projectable};
use hibana_wasip1_runtime::{
    ChoreoFsFile, ChoreoFsFiles,
    choreofs::{ChoreoFsObject, FdSpec, ObjectId},
    protocol::{self, FdBinding, FdReadRow, FdWriteRow},
};

const SCANNER: u8 = 53;
const DEPOSITOR: u8 = 54;
const ETCHER: u8 = 55;
const FAB_FILES: u8 = 56;
const CD_METROLOGY: u8 = 57;
const FILM_METROLOGY: u8 = 58;
const ETCH_METROLOGY: u8 = 59;
const STEPPER_CLOSED: u8 = 175;
const DEP_CLOSED: u8 = 176;
const ETCH_CLOSED: u8 = 177;
type ScansClosed = g::Msg<178, i32>;
type PublishValidation = g::Msg<180, ()>;
type ValidationPublished = g::Msg<181, ()>;
type Alignment = g::Msg<DEPOSITOR_ALIGNMENT, InstrumentRequest<DEPOSITOR_ALIGNMENT>>;
type Aligned<'a> = g::Msg<182, &'a [u8]>;
type ConfirmDeposition = g::Msg<183, ()>;
type DepositionReady<'a> = g::Msg<184, &'a [u8]>;
type EtchRate = MonitorRequest<ETCH_RATE>;
type EtchRated<'a> = g::Msg<185, &'a [u8]>;
type Stress = Dimension<FILM_STRESS>;
type StressReading<'a> = g::Msg<186, &'a [u8]>;
type ConfirmEtch = g::Msg<187, ()>;
type EtchReady<'a> = g::Msg<188, &'a [u8]>;
type ReserveEtchMonitor = g::Msg<189, ()>;
type ReserveValidationMonitor = g::Msg<190, ()>;
type ReserveChamber = g::Msg<191, ()>;
type Dose = MonitorRequest<EXPOSURE_DOSE>;
type Dosed<'a> = MonitorReading<'a, EXPOSURE_DOSE>;
type ReadProfile = Dimension<ETCH_PROFILE>;
type ReadProfileResult<'a> = Reading<'a, ETCH_PROFILE>;
type ProfileReadPassed<'a> = g::Msg<215, ReviewReply<'a, true>>;
type ProfileReadFailed<'a> = g::Msg<216, ReviewReply<'a, false>>;
type ReturnedAfterSuccess<'a, const RESOURCE: u8> = g::Msg<217, hibana::Endpoint<'a, RESOURCE>>;
type ReturnedForRetry<'a, const RESOURCE: u8> = g::Msg<218, hibana::Endpoint<'a, RESOURCE>>;
type CdAccepted<'a> = g::Msg<219, ReviewReply<'a, true>>;
type CdRejected<'a> = g::Msg<220, ReviewReply<'a, false>>;
type ThicknessAccepted<'a> = g::Msg<221, ReviewReply<'a, true>>;
type ThicknessRejected<'a> = g::Msg<222, ReviewReply<'a, false>>;
type ProfileAccepted<'a> = g::Msg<223, ReviewReply<'a, true>>;
type ProfileRejected<'a> = g::Msg<224, ReviewReply<'a, false>>;
type CdReworkDoseFailed<'a> = g::Msg<225, ReviewReply<'a, false>>;
type CdReworkProfileFailed<'a> = g::Msg<226, ReviewReply<'a, false>>;
type ThicknessReworkRateFailed<'a> = g::Msg<227, ReviewReply<'a, false>>;
type ProfileReworkEtchFailed<'a> = g::Msg<228, ReviewReply<'a, false>>;
type ProfileReworkRateFailed<'a> = g::Msg<229, ReviewReply<'a, false>>;
type ReplacementEvidence<'a> = g::Msg<230, &'a [u8]>;
type MeasurementClosed<'a, const ROLE: u8> = g::Msg<ROLE, hibana::Endpoint<'a, ROLE>>;
type InspectPattern = MonitorRequest<ETCH_ENDPOINT>;
type PatternInspection<'a> = MonitorReading<'a, ETCH_ENDPOINT>;
type ReserveDoseMonitor = g::Msg<192, ()>;
type ReserveProfileReader = g::Msg<193, ()>;
type ConfirmLithography = g::Msg<194, ()>;
type LithographyReady<'a> = g::Msg<195, &'a [u8]>;
type ReserveFinishingMeter = g::Msg<196, ()>;
type PublishLot = g::Msg<197, ()>;
type LotPublished = g::Msg<198, ()>;
type FabValidation<'a, const ROLE: u8> = g::Msg<ROLE, WaferReading<'a, MONITOR>>;
type LotDisposition<'a, const ROLE: u8> = g::Msg<ROLE, &'a [u8]>;
type OverlayStage = g::Msg<200, InstrumentRequest<METROLOGY>>;
type OverlayMeter = g::Msg<201, InstrumentRequest<METROLOGY>>;
type CdStage = g::Msg<202, InstrumentRequest<FINAL_CD>>;
type CdMeter = g::Msg<203, InstrumentRequest<FINAL_CD>>;
type DatumStage = g::Msg<204, InstrumentRequest<REFERENCE_DATUM>>;
type DatumMeter = g::Msg<205, InstrumentRequest<REFERENCE_DATUM>>;
type FinishValidation<'a> = g::Msg<206, WaferReading<'a, MONITOR>>;
type Investigation = Dimension<YIELD_INVESTIGATION>;
type InvestigationResult<'a> = Reading<'a, YIELD_INVESTIGATION>;
type HaltMeasurement = Dimension<YIELD_MEASUREMENT>;
type HaltMeasurementResult<'a> = Reading<'a, YIELD_MEASUREMENT>;
type InvestigationMonitor = g::Msg<209, InstrumentRequest<YIELD_INVESTIGATION>>;
type InvestigationMeter = g::Msg<210, InstrumentRequest<YIELD_INVESTIGATION>>;
type MeasurementMonitor = g::Msg<211, InstrumentRequest<YIELD_MEASUREMENT>>;
type MeasurementMeter = g::Msg<212, InstrumentRequest<YIELD_MEASUREMENT>>;
type InvestigationPassed<'a> = g::Msg<233, ReviewReply<'a, true>>;
type InvestigationFailed<'a> = g::Msg<234, ReviewReply<'a, false>>;
type HaltMeasurementPassed<'a> = g::Msg<235, ReviewReply<'a, true>>;
type HaltMeasurementFailed<'a> = g::Msg<236, ReviewReply<'a, false>>;
type EtchScanPassed<'a> = g::Msg<242, ReviewReply<'a, true>>;
type EtchScanFailed<'a> = g::Msg<243, ReviewReply<'a, false>>;
type OverlayPassed<'a> = g::Msg<244, ReviewReply<'a, true>>;
type OverlayFailed<'a> = g::Msg<245, ReviewReply<'a, false>>;
type FinalCdPassed<'a> = g::Msg<246, ReviewReply<'a, true>>;
type FinalCdFailed<'a> = g::Msg<247, ReviewReply<'a, false>>;
type ThicknessVerificationPassed<'a> = g::Msg<248, ReviewReply<'a, true>>;
type ThicknessVerificationFailed<'a> = g::Msg<249, ReviewReply<'a, false>>;
type UniformityPassed<'a> = g::Msg<250, ReviewReply<'a, true>>;
type UniformityFailed<'a> = g::Msg<251, ReviewReply<'a, false>>;
const LITHO_STATUS: u8 = 213;
const DEP_STATUS: u8 = 231;
const ETCH_STATUS: u8 = 232;
type FabricationStatus<'a, const LABEL: u8> = g::Msg<LABEL, &'a [u8]>;
type MonitoringClosed = g::Msg<214, ()>;
type LoanClosed<const LABEL: u8> = g::Msg<LABEL, i32>;
type ReserveInstrument<const ROLE: u8> = g::Msg<ROLE, ()>;
type ScanStep<const KIND: u8, const ROLE: u8> = g::Msg<ROLE, InstrumentRequest<KIND>>;

fn scan_instruments<const KIND: u8>() -> impl Projectable {
    g::par(
        g::send::<SCANNER, STAGE, ScanStep<KIND, STAGE>>(),
        g::par(
            g::send::<SCANNER, CVD_STAGE, ScanStep<KIND, CVD_STAGE>>(),
            g::send::<SCANNER, RIE, ScanStep<KIND, RIE>>(),
        ),
    )
}

fn choreography() -> impl Projectable {
    let scan_loans = g::par(
        g::seq(
            g::send::<SCANNER, STAGE, ReserveInstrument<STEPPER>>(),
            g::send::<STEPPER, SCANNER, Loan<STAGE>>(),
        ),
        g::par(
            g::seq(
                g::send::<SCANNER, CVD_STAGE, ReserveInstrument<DEP>>(),
                g::send::<DEP, SCANNER, Loan<CVD_STAGE>>(),
            ),
            g::seq(
                g::send::<SCANNER, RIE, ReserveInstrument<ETCH_OPERATOR>>(),
                g::send::<ETCH_OPERATOR, SCANNER, Loan<RIE>>(),
            ),
        ),
    );
    let scan_returns = g::par(
        g::send::<SCANNER, STEPPER, Loan<STAGE>>(),
        g::par(
            g::send::<SCANNER, DEP, Loan<CVD_STAGE>>(),
            g::send::<SCANNER, ETCH_OPERATOR, Loan<RIE>>(),
        ),
    );

    let stepper_scan = g::seq(
        g::send::<WAFER, SCANNER, Dimension<STEPPER_CONTAMINATION>>(),
        g::seq(
            scan_loans,
            g::seq(
                scan_instruments::<STEPPER_CONTAMINATION>(),
                g::seq(
                    scan_returns,
                    g::send::<SCANNER, WAFER, Reading<STEPPER_CONTAMINATION>>(),
                ),
            ),
        ),
    );
    let deposition_scan = g::seq(
        g::send::<WAFER, SCANNER, Dimension<DEPOSITION_CONTAMINATION>>(),
        g::seq(
            scan_loans,
            g::seq(
                scan_instruments::<DEPOSITION_CONTAMINATION>(),
                g::seq(
                    scan_returns,
                    g::send::<SCANNER, WAFER, Reading<DEPOSITION_CONTAMINATION>>(),
                ),
            ),
        ),
    );
    let etch_scan_request = g::send::<WAFER, SCANNER, Dimension<ETCH_CONTAMINATION>>();
    let etch_scan_instruments = scan_instruments::<ETCH_CONTAMINATION>();
    let etch_scan_reply = g::send::<SCANNER, WAFER, Reading<ETCH_CONTAMINATION>>();
    let etch_scan_passed = g::seq(g::send::<SCANNER, RIE, EtchScanPassed>(), etch_scan_reply);
    let etch_scan_failed = g::seq(g::send::<SCANNER, RIE, EtchScanFailed>(), etch_scan_reply);
    let etch_scan = g::seq(
        g::seq(etch_scan_request, g::seq(scan_loans, etch_scan_instruments)),
        g::seq(
            g::route(
                etch_scan_passed,
                g::seq(
                    g::seq(
                        etch_scan_failed,
                        g::seq(etch_scan_request, etch_scan_instruments),
                    )
                    .roll(),
                    etch_scan_passed,
                ),
            ),
            scan_returns,
        ),
    );
    let scans = g::route(
        g::seq(
            stepper_scan,
            g::route(
                g::seq(deposition_scan, etch_scan),
                g::seq(etch_scan, deposition_scan),
            ),
        ),
        g::route(
            g::seq(
                deposition_scan,
                g::route(
                    g::seq(stepper_scan, etch_scan),
                    g::seq(etch_scan, stepper_scan),
                ),
            ),
            g::seq(
                etch_scan,
                g::route(
                    g::seq(stepper_scan, deposition_scan),
                    g::seq(deposition_scan, stepper_scan),
                ),
            ),
        ),
    );
    let close = g::seq(
        g::send::<WAFER, SCANNER, ScansClosed>(),
        g::par(
            g::send::<SCANNER, STAGE, LoanClosed<STEPPER_CLOSED>>(),
            g::par(
                g::send::<SCANNER, CVD_STAGE, LoanClosed<DEP_CLOSED>>(),
                g::send::<SCANNER, RIE, LoanClosed<ETCH_CLOSED>>(),
            ),
        ),
    );
    let read_validation = g::seq(
        g::send::<WAFER, ALIGNER, protocol::FdReadReqMsg>(),
        g::send::<ALIGNER, WAFER, protocol::FdReadRetMsg>(),
    );
    let mount = g::seq(
        g::send::<WAFER, SCANNER, Mount>(),
        g::seq(
            g::par(
                g::seq(
                    g::send::<SCANNER, STAGE, ReserveInstrument<STEPPER>>(),
                    g::send::<STEPPER, SCANNER, Loan<STAGE>>(),
                ),
                g::seq(
                    g::send::<SCANNER, METROLOGY, ReserveFinishingMeter>(),
                    g::send::<METROLOGY, SCANNER, Loan<METER>>(),
                ),
            ),
            g::seq(
                g::send::<SCANNER, STAGE, Mount>(),
                g::send::<SCANNER, WAFER, Mounted>(),
            ),
        ),
    );
    let measure_overlay = g::seq(
        g::send::<WAFER, SCANNER, Measure>(),
        g::par(
            g::send::<SCANNER, STAGE, OverlayStage>(),
            g::send::<SCANNER, METER, OverlayMeter>(),
        ),
    );
    let overlay_reply = g::send::<SCANNER, WAFER, Measured>();
    let overlay_passed = g::seq(g::send::<SCANNER, METER, OverlayPassed>(), overlay_reply);
    let overlay_failed = g::seq(g::send::<SCANNER, METER, OverlayFailed>(), overlay_reply);
    let overlay = g::seq(
        g::seq(mount, measure_overlay),
        g::route(
            overlay_passed,
            g::seq(
                g::seq(overlay_failed, measure_overlay).roll(),
                overlay_passed,
            ),
        ),
    );
    let measure_cd = g::seq(
        g::send::<LITHO_INBOX, SCANNER, Dimension<FINAL_CD>>(),
        g::par(
            g::send::<SCANNER, STAGE, CdStage>(),
            g::send::<SCANNER, METER, CdMeter>(),
        ),
    );
    let cd_reply = g::send::<SCANNER, LITHO_INBOX, Reading<FINAL_CD>>();
    let cd_passed = g::seq(g::send::<SCANNER, METER, FinalCdPassed>(), cd_reply);
    let cd_failed = g::seq(g::send::<SCANNER, METER, FinalCdFailed>(), cd_reply);
    let final_cd = g::seq(
        measure_cd,
        g::route(
            cd_passed,
            g::seq(g::seq(cd_failed, measure_cd).roll(), cd_passed),
        ),
    );
    let measure_thickness = g::seq(
        g::send::<DEP_INBOX, SCANNER, Dimension<THICKNESS_VERIFICATION>>(),
        g::send::<SCANNER, METER, Dimension<THICKNESS_VERIFICATION>>(),
    );
    let thickness_reply = g::send::<SCANNER, DEP_INBOX, Reading<THICKNESS_VERIFICATION>>();
    let thickness_passed = g::seq(
        g::send::<SCANNER, METER, ThicknessVerificationPassed>(),
        thickness_reply,
    );
    let thickness_failed = g::seq(
        g::send::<SCANNER, METER, ThicknessVerificationFailed>(),
        thickness_reply,
    );
    let thickness_verification = g::seq(
        measure_thickness,
        g::route(
            thickness_passed,
            g::seq(
                g::seq(thickness_failed, measure_thickness).roll(),
                thickness_passed,
            ),
        ),
    );
    let datum = g::seq(
        g::send::<DEP_INBOX, SCANNER, Dimension<REFERENCE_DATUM>>(),
        g::seq(
            g::par(
                g::send::<SCANNER, STAGE, DatumStage>(),
                g::send::<SCANNER, METER, DatumMeter>(),
            ),
            g::send::<SCANNER, DEP_INBOX, Reading<REFERENCE_DATUM>>(),
        ),
    );
    let film_verification = g::seq(thickness_verification, datum);
    let post_calibration = g::seq(
        g::route(
            g::seq(final_cd, film_verification),
            g::seq(film_verification, final_cd),
        ),
        g::par(
            g::send::<SCANNER, STEPPER, Loan<STAGE>>(),
            g::send::<SCANNER, METROLOGY, Loan<METER>>(),
        ),
    );
    let integrity = g::seq(
        g::send::<WAFER, SCANNER, Film>(),
        g::seq(
            g::seq(
                g::send::<SCANNER, CVD_STAGE, ReserveInstrument<DEP>>(),
                g::send::<DEP, SCANNER, Loan<CVD_STAGE>>(),
            ),
            g::seq(
                g::send::<SCANNER, CVD_STAGE, Film>(),
                g::seq(
                    g::send::<SCANNER, DEP, Loan<CVD_STAGE>>(),
                    g::send::<SCANNER, WAFER, FilmResult>(),
                ),
            ),
        ),
    );
    let uniformity_request = g::send::<WAFER, SCANNER, Uniformity>();
    let uniformity_loan = g::seq(
        g::send::<SCANNER, RIE, ReserveInstrument<ETCH_OPERATOR>>(),
        g::send::<ETCH_OPERATOR, SCANNER, Loan<RIE>>(),
    );
    let uniformity_instrument = g::send::<SCANNER, RIE, Uniformity>();
    let uniformity_reply = g::send::<SCANNER, WAFER, UniformityResult>();
    let uniformity_passed = g::seq(
        g::send::<SCANNER, RIE, UniformityPassed>(),
        uniformity_reply,
    );
    let uniformity_failed = g::seq(
        g::send::<SCANNER, RIE, UniformityFailed>(),
        uniformity_reply,
    );
    let uniformity = g::seq(
        g::seq(
            uniformity_request,
            g::seq(uniformity_loan, uniformity_instrument),
        ),
        g::seq(
            g::route(
                uniformity_passed,
                g::seq(
                    g::seq(
                        uniformity_failed,
                        g::seq(uniformity_request, uniformity_instrument),
                    )
                    .roll(),
                    uniformity_passed,
                ),
            ),
            g::send::<SCANNER, ETCH_OPERATOR, Loan<RIE>>(),
        ),
    );
    let qualification = g::route(g::seq(integrity, uniformity), g::seq(uniformity, integrity));
    let lot_disposition = g::seq(
        g::send::<WAFER, SCANNER, PublishLot>(),
        g::seq(
            g::par(
                g::send::<SCANNER, LITHO_INBOX, LotDisposition<LITHO_INBOX>>(),
                g::par(
                    g::send::<SCANNER, DEP_INBOX, LotDisposition<DEP_INBOX>>(),
                    g::send::<SCANNER, ETCH_INBOX, LotDisposition<ETCH_INBOX>>(),
                ),
            ),
            g::send::<SCANNER, WAFER, LotPublished>(),
        ),
    );
    let inspections = g::seq(
        scans,
        g::seq(
            overlay,
            g::seq(
                post_calibration,
                g::seq(qualification, g::seq(lot_disposition, close)),
            ),
        ),
    );
    let inspections = g::seq(read_validation.roll(), inspections);
    let growth = g::seq(
        g::send::<DEP_INBOX, CVD_STAGE, Growth>(),
        g::send::<CVD_STAGE, DEP_INBOX, Grown>(),
    );
    let load_etch = g::seq(
        g::send::<ETCH_INBOX, RIE, ReactiveEtch>(),
        g::send::<RIE, ETCH_POWER, ReactiveEtch>(),
    );
    let etch_reply = g::send::<RIE, ETCH_INBOX, EtchResult>();
    let loaded_etch = g::seq(g::send::<RIE, ETCH_POWER, EtchLoaded>(), etch_reply);
    let retry_etch = g::seq(
        g::send::<RIE, ETCH_POWER, EtchFailed>(),
        g::seq(etch_reply, load_etch),
    );
    let profile_rework_etch_failure = g::seq(
        g::send::<RIE, ETCH_POWER, ProfileReworkEtchFailed>(),
        g::seq(etch_reply, load_etch),
    );
    let profile_rework_etch = g::seq(
        load_etch,
        g::route(
            loaded_etch,
            g::seq(profile_rework_etch_failure.roll(), loaded_etch),
        ),
    );
    let reactive_etch = g::seq(
        load_etch,
        g::route(loaded_etch, g::seq(retry_etch.roll(), loaded_etch)),
    );
    let check_deposition_rate = g::seq(
        g::send::<DEP_INBOX, CVD_STAGE, Rate>(),
        g::seq(
            g::seq(
                g::send::<DEP, MONITOR_STATION, ReserveInstrument<MONITOR_STATION>>(),
                g::send::<MONITOR_STATION, DEP, Loan<MONITOR>>(),
            ),
            g::send::<CVD_STAGE, MONITOR, Rate>(),
        ),
    );
    let rate_passed = g::seq(
        g::send::<CVD_STAGE, DEP, RatePassed>(),
        g::seq(
            g::send::<DEP, MONITOR_STATION, ReturnedAfterSuccess<MONITOR>>(),
            g::send::<CVD_STAGE, DEP_INBOX, RateResult>(),
        ),
    );
    let rate_failed = g::seq(
        g::send::<CVD_STAGE, DEP, RateFailed>(),
        g::seq(
            g::send::<DEP, MONITOR_STATION, ReturnedForRetry<MONITOR>>(),
            g::send::<CVD_STAGE, DEP_INBOX, RateResult>(),
        ),
    );
    let thickness_rework_rate_failure = g::seq(
        g::send::<CVD_STAGE, DEP, ThicknessReworkRateFailed>(),
        g::seq(
            g::send::<DEP, MONITOR_STATION, ReturnedForRetry<MONITOR>>(),
            g::send::<CVD_STAGE, DEP_INBOX, RateResult>(),
        ),
    );
    let thickness_rework_rate = g::seq(
        check_deposition_rate,
        g::route(
            rate_passed,
            g::seq(
                g::seq(thickness_rework_rate_failure, check_deposition_rate).roll(),
                rate_passed,
            ),
        ),
    );
    let deposition_rate = g::seq(
        check_deposition_rate,
        g::route(
            rate_passed,
            g::seq(
                g::seq(rate_failed, check_deposition_rate).roll(),
                rate_passed,
            ),
        ),
    );
    let check_etch_rate = g::seq(
        g::send::<ETCH_INBOX, RIE, EtchRate>(),
        g::seq(
            g::seq(
                g::send::<ETCH_OPERATOR, MONITOR_STATION, ReserveEtchMonitor>(),
                g::send::<MONITOR_STATION, ETCH_OPERATOR, Loan<MONITOR>>(),
            ),
            g::send::<RIE, MONITOR, EtchRate>(),
        ),
    );
    let etch_rate_passed = g::seq(
        g::send::<RIE, ETCH_OPERATOR, EtchRatePassed>(),
        g::seq(
            g::send::<ETCH_OPERATOR, MONITOR_STATION, ReturnedAfterSuccess<MONITOR>>(),
            g::send::<RIE, ETCH_INBOX, EtchRated>(),
        ),
    );
    let etch_rate_failed = g::seq(
        g::send::<RIE, ETCH_OPERATOR, EtchRateFailed>(),
        g::seq(
            g::send::<ETCH_OPERATOR, MONITOR_STATION, ReturnedForRetry<MONITOR>>(),
            g::send::<RIE, ETCH_INBOX, EtchRated>(),
        ),
    );
    let profile_rework_rate_failure = g::seq(
        g::send::<RIE, ETCH_OPERATOR, ProfileReworkRateFailed>(),
        g::seq(
            g::send::<ETCH_OPERATOR, MONITOR_STATION, ReturnedForRetry<MONITOR>>(),
            g::send::<RIE, ETCH_INBOX, EtchRated>(),
        ),
    );
    let profile_rework_rate = g::seq(
        check_etch_rate,
        g::route(
            etch_rate_passed,
            g::seq(
                g::seq(profile_rework_rate_failure, check_etch_rate).roll(),
                etch_rate_passed,
            ),
        ),
    );
    let etch_rate = g::seq(
        check_etch_rate,
        g::route(
            etch_rate_passed,
            g::seq(
                g::seq(etch_rate_failed, check_etch_rate).roll(),
                etch_rate_passed,
            ),
        ),
    );
    let alignment = g::seq(
        g::send::<DEP_INBOX, CVD_STAGE, Alignment>(),
        g::seq(
            g::seq(
                g::send::<DEP, STAGE, ReserveInstrument<STEPPER>>(),
                g::send::<STEPPER, DEP, Loan<STAGE>>(),
            ),
            g::seq(
                g::send::<CVD_STAGE, STAGE, Alignment>(),
                g::seq(
                    g::send::<DEP, STEPPER, Loan<STAGE>>(),
                    g::send::<CVD_STAGE, DEP_INBOX, Aligned>(),
                ),
            ),
        ),
    );
    let stress = g::seq(
        g::send::<ETCH_INBOX, RIE, Stress>(),
        g::seq(
            g::seq(
                g::send::<ETCH_OPERATOR, CVD_STAGE, ReserveChamber>(),
                g::send::<DEP, ETCH_OPERATOR, Loan<CVD_STAGE>>(),
            ),
            g::seq(
                g::send::<RIE, CVD_STAGE, Stress>(),
                g::seq(
                    g::send::<ETCH_OPERATOR, DEP, Loan<CVD_STAGE>>(),
                    g::send::<RIE, ETCH_INBOX, StressReading>(),
                ),
            ),
        ),
    );
    let both_loaded = g::route(
        g::seq(deposition_rate, g::par(alignment, etch_rate)),
        g::seq(etch_rate, g::seq(deposition_rate, alignment)),
    );
    let after_growth = g::route(
        g::seq(
            deposition_rate,
            g::par(alignment, g::seq(reactive_etch, etch_rate)),
        ),
        g::seq(reactive_etch, both_loaded),
    );
    let after_etch_rate = g::route(
        g::seq(stress, g::seq(growth, g::seq(deposition_rate, alignment))),
        g::seq(growth, g::seq(deposition_rate, g::seq(alignment, stress))),
    );
    let after_reactive_etch = g::route(
        g::seq(etch_rate, after_etch_rate),
        g::seq(growth, g::seq(both_loaded, stress)),
    );
    let etch_started = g::seq(reactive_etch, after_reactive_etch);
    let exposure = g::seq(
        g::send::<LITHO_INBOX, STAGE, Expose>(),
        g::send::<STAGE, LITHO_INBOX, Exposed>(),
    );
    let check_dose = g::seq(
        g::send::<LITHO_INBOX, STAGE, Dose>(),
        g::seq(
            g::seq(
                g::send::<STEPPER, MONITOR_STATION, ReserveDoseMonitor>(),
                g::send::<MONITOR_STATION, STEPPER, Loan<MONITOR>>(),
            ),
            g::send::<STAGE, MONITOR, Dose>(),
        ),
    );
    let dose_passed = g::seq(
        g::send::<STAGE, STEPPER, DosePassed>(),
        g::seq(
            g::send::<STEPPER, MONITOR_STATION, ReturnedAfterSuccess<MONITOR>>(),
            g::send::<STAGE, LITHO_INBOX, Dosed>(),
        ),
    );
    let dose_retry = g::seq(
        g::send::<STEPPER, MONITOR_STATION, ReturnedForRetry<MONITOR>>(),
        g::send::<STAGE, LITHO_INBOX, Dosed>(),
    );
    let dose_failed = g::seq(g::send::<STAGE, STEPPER, DoseFailed>(), dose_retry);
    let dose = g::seq(
        check_dose,
        g::route(
            dose_passed,
            g::seq(g::seq(dose_failed, check_dose).roll(), dose_passed),
        ),
    );
    let cd_rework_dose = g::seq(
        check_dose,
        g::route(
            dose_passed,
            g::seq(
                g::seq(
                    g::seq(g::send::<STAGE, STEPPER, CdReworkDoseFailed>(), dose_retry),
                    check_dose,
                )
                .roll(),
                dose_passed,
            ),
        ),
    );
    let read_profile = g::seq(
        g::send::<LITHO_INBOX, STAGE, ReadProfile>(),
        g::seq(
            g::seq(
                g::send::<STEPPER, RIE, ReserveProfileReader>(),
                g::send::<ETCH_OPERATOR, STEPPER, Loan<RIE>>(),
            ),
            g::send::<STAGE, RIE, ReadProfile>(),
        ),
    );
    let profile_passed = g::seq(
        g::send::<STAGE, STEPPER, ProfileReadPassed>(),
        g::seq(
            g::send::<STEPPER, ETCH_OPERATOR, ReturnedAfterSuccess<RIE>>(),
            g::send::<STAGE, LITHO_INBOX, ReadProfileResult>(),
        ),
    );
    let profile_retry = g::seq(
        g::send::<STEPPER, ETCH_OPERATOR, ReturnedForRetry<RIE>>(),
        g::send::<STAGE, LITHO_INBOX, ReadProfileResult>(),
    );
    let profile_failed = g::seq(
        g::send::<STAGE, STEPPER, ProfileReadFailed>(),
        profile_retry,
    );
    let profile_read = g::seq(
        read_profile,
        g::route(
            profile_passed,
            g::seq(g::seq(profile_failed, read_profile).roll(), profile_passed),
        ),
    );
    let cd_rework_profile = g::seq(
        read_profile,
        g::route(
            profile_passed,
            g::seq(
                g::seq(
                    g::seq(
                        g::send::<STAGE, STEPPER, CdReworkProfileFailed>(),
                        profile_retry,
                    ),
                    read_profile,
                )
                .roll(),
                profile_passed,
            ),
        ),
    );
    let pattern = g::seq(
        g::send::<LITHO_INBOX, RIE, PatternEtch>(),
        g::seq(
            g::send::<RIE, ETCH_POWER, PatternEtch>(),
            g::send::<RIE, LITHO_INBOX, PatternResult>(),
        ),
    );
    let inspection = g::seq(
        g::send::<LITHO_INBOX, RIE, InspectPattern>(),
        g::seq(
            g::seq(
                g::send::<ETCH_OPERATOR, MONITOR_STATION, ReserveEtchMonitor>(),
                g::send::<MONITOR_STATION, ETCH_OPERATOR, Loan<MONITOR>>(),
            ),
            g::seq(
                g::send::<RIE, MONITOR, InspectPattern>(),
                g::seq(
                    g::send::<ETCH_OPERATOR, MONITOR_STATION, Loan<MONITOR>>(),
                    g::send::<RIE, LITHO_INBOX, PatternInspection>(),
                ),
            ),
        ),
    );
    let release_stepper = g::seq(dose, profile_read);
    let finish_pattern = g::seq(pattern, inspection);
    let after_exposure = g::seq(release_stepper, finish_pattern);
    let lithography = g::seq(exposure, after_exposure);
    let exposure_after_alignment = g::seq(
        g::par(g::seq(exposure, dose), stress),
        g::seq(profile_read, finish_pattern),
    );
    let after_deposition_start = g::seq(after_growth, stress);
    let films = g::route(g::seq(growth, after_deposition_start), etch_started);
    let prepare_alignment = g::route(
        g::seq(
            dose,
            g::route(
                g::seq(profile_read, deposition_rate),
                g::seq(deposition_rate, profile_read),
            ),
        ),
        g::seq(deposition_rate, release_stepper),
    );
    let lithography_and_growth = g::seq(
        prepare_alignment,
        g::seq(
            g::par(
                g::seq(finish_pattern, g::seq(reactive_etch, etch_rate)),
                alignment,
            ),
            stress,
        ),
    );
    let after_etch_release = g::route(
        g::seq(
            profile_read,
            g::route(
                g::seq(
                    finish_pattern,
                    g::seq(growth, g::seq(deposition_rate, alignment)),
                ),
                g::seq(
                    growth,
                    g::route(
                        g::seq(deposition_rate, g::par(finish_pattern, alignment)),
                        g::seq(
                            pattern,
                            g::route(
                                g::seq(inspection, g::seq(deposition_rate, alignment)),
                                g::seq(deposition_rate, g::par(inspection, alignment)),
                            ),
                        ),
                    ),
                ),
            ),
        ),
        g::seq(
            growth,
            g::seq(
                g::par(profile_read, deposition_rate),
                g::par(finish_pattern, alignment),
            ),
        ),
    );
    let lithography_and_etch = g::seq(
        g::route(
            g::seq(dose, g::seq(etch_rate, stress)),
            g::seq(etch_rate, g::par(dose, stress)),
        ),
        after_etch_release,
    );
    let fabrication = g::route(
        g::seq(
            exposure,
            g::route(
                g::seq(after_exposure, films),
                g::route(
                    g::seq(growth, lithography_and_growth),
                    g::seq(reactive_etch, lithography_and_etch),
                ),
            ),
        ),
        g::route(
            g::seq(
                growth,
                g::route(
                    g::seq(after_growth, exposure_after_alignment),
                    g::seq(exposure, lithography_and_growth),
                ),
            ),
            g::seq(
                reactive_etch,
                g::route(
                    g::seq(growth, g::seq(both_loaded, exposure_after_alignment)),
                    g::route(
                        g::seq(etch_rate, g::seq(after_etch_rate, lithography)),
                        g::seq(exposure, lithography_and_etch),
                    ),
                ),
            ),
        ),
    );
    let film_rework = g::seq(growth, g::seq(thickness_rework_rate, alignment));
    let etch_rework = g::seq(profile_rework_etch, g::seq(profile_rework_rate, stress));
    let replacement_evidence = g::send::<METROLOGY, MEASURE_FILE, ReplacementEvidence>();
    let cd_confirmation = g::seq(
        g::send::<CD_METROLOGY, RIE, ConfirmLithography>(),
        g::send::<RIE, CD_METROLOGY, LithographyReady>(),
    );
    let request_cd = g::send::<MEASURE_FILE, METROLOGY, Dimension<CD>>();
    let measure_cd = g::seq(request_cd, cd_confirmation);
    let remeasure_cd = g::seq(cd_confirmation, g::seq(replacement_evidence, request_cd));
    let cd_accepted = g::seq(
        g::send::<CD_METROLOGY, RIE, CdAccepted>(),
        g::seq(
            g::send::<CD_METROLOGY, ETCH_POWER, CdAccepted>(),
            g::seq(
                g::send::<CD_METROLOGY, STAGE, CdAccepted>(),
                g::seq(
                    g::send::<CD_METROLOGY, MONITOR_STATION, CdAccepted>(),
                    g::seq(
                        g::send::<CD_METROLOGY, LITHO_INBOX, FabricationStatus<LITHO_STATUS>>(),
                        g::send::<METROLOGY, MEASURE_FILE, Reading<CD>>(),
                    ),
                ),
            ),
        ),
    );
    let cd_rejected = g::seq(
        g::send::<CD_METROLOGY, RIE, CdRejected>(),
        g::seq(
            g::send::<CD_METROLOGY, ETCH_POWER, CdRejected>(),
            g::seq(
                g::send::<CD_METROLOGY, STAGE, CdRejected>(),
                g::seq(
                    g::send::<CD_METROLOGY, MONITOR_STATION, CdRejected>(),
                    g::seq(
                        g::send::<CD_METROLOGY, LITHO_INBOX, FabricationStatus<LITHO_STATUS>>(),
                        g::send::<METROLOGY, MEASURE_FILE, Reading<CD>>(),
                    ),
                ),
            ),
        ),
    );
    let cd_rework = g::seq(
        exposure,
        g::seq(cd_rework_dose, g::seq(cd_rework_profile, finish_pattern)),
    );
    let cd = g::seq(
        measure_cd,
        g::seq(
            g::route(
                cd_accepted,
                g::seq(
                    g::seq(cd_rejected, g::seq(cd_rework, remeasure_cd)).roll(),
                    cd_accepted,
                ),
            ),
            g::seq(
                g::send::<METROLOGY, CONTROL_FILE, MeasurementReport<MEASUREMENT_REPORT>>(),
                g::send::<METROLOGY, STAGE, MeasurementClosed<CD_METROLOGY>>(),
            ),
        ),
    );
    let thickness_confirmation = g::seq(
        g::send::<FILM_METROLOGY, CVD_STAGE, ConfirmDeposition>(),
        g::send::<CVD_STAGE, FILM_METROLOGY, DepositionReady>(),
    );
    let request_thickness = g::send::<MEASURE_FILE, METROLOGY, Dimension<THICKNESS>>();
    let measure_thickness = g::seq(request_thickness, thickness_confirmation);
    let remeasure_thickness = g::seq(
        thickness_confirmation,
        g::seq(replacement_evidence, request_thickness),
    );
    let thickness_accepted = g::seq(
        g::send::<FILM_METROLOGY, CVD_STAGE, ThicknessAccepted>(),
        g::seq(
            g::send::<FILM_METROLOGY, STAGE, ThicknessAccepted>(),
            g::seq(
                g::send::<FILM_METROLOGY, MONITOR_STATION, ThicknessAccepted>(),
                g::seq(
                    g::send::<FILM_METROLOGY, DEP_INBOX, FabricationStatus<DEP_STATUS>>(),
                    g::send::<METROLOGY, MEASURE_FILE, Reading<THICKNESS>>(),
                ),
            ),
        ),
    );
    let thickness_rejected = g::seq(
        g::send::<FILM_METROLOGY, CVD_STAGE, ThicknessRejected>(),
        g::seq(
            g::send::<FILM_METROLOGY, STAGE, ThicknessRejected>(),
            g::seq(
                g::send::<FILM_METROLOGY, MONITOR_STATION, ThicknessRejected>(),
                g::seq(
                    g::send::<FILM_METROLOGY, DEP_INBOX, FabricationStatus<DEP_STATUS>>(),
                    g::send::<METROLOGY, MEASURE_FILE, Reading<THICKNESS>>(),
                ),
            ),
        ),
    );
    let thickness = g::seq(
        measure_thickness,
        g::seq(
            g::route(
                thickness_accepted,
                g::seq(
                    g::seq(thickness_rejected, g::seq(film_rework, remeasure_thickness)).roll(),
                    thickness_accepted,
                ),
            ),
            g::seq(
                g::send::<METROLOGY, CONTROL_FILE, MeasurementReport<MEASUREMENT_REPORT>>(),
                g::send::<METROLOGY, STAGE, MeasurementClosed<FILM_METROLOGY>>(),
            ),
        ),
    );
    let profile_confirmation = g::seq(
        g::send::<ETCH_METROLOGY, RIE, ConfirmEtch>(),
        g::send::<RIE, ETCH_METROLOGY, EtchReady>(),
    );
    let request_profile = g::send::<MEASURE_FILE, METROLOGY, Dimension<PROFILE>>();
    let measure_profile = g::seq(request_profile, profile_confirmation);
    let remeasure_profile = g::seq(
        profile_confirmation,
        g::seq(replacement_evidence, request_profile),
    );
    let profile_accepted = g::seq(
        g::send::<ETCH_METROLOGY, RIE, ProfileAccepted>(),
        g::seq(
            g::send::<ETCH_METROLOGY, ETCH_POWER, ProfileAccepted>(),
            g::seq(
                g::send::<ETCH_METROLOGY, CVD_STAGE, ProfileAccepted>(),
                g::seq(
                    g::send::<ETCH_METROLOGY, MONITOR_STATION, ProfileAccepted>(),
                    g::seq(
                        g::send::<ETCH_METROLOGY, ETCH_INBOX, FabricationStatus<ETCH_STATUS>>(),
                        g::send::<METROLOGY, MEASURE_FILE, Reading<PROFILE>>(),
                    ),
                ),
            ),
        ),
    );
    let profile_rejected = g::seq(
        g::send::<ETCH_METROLOGY, RIE, ProfileRejected>(),
        g::seq(
            g::send::<ETCH_METROLOGY, ETCH_POWER, ProfileRejected>(),
            g::seq(
                g::send::<ETCH_METROLOGY, CVD_STAGE, ProfileRejected>(),
                g::seq(
                    g::send::<ETCH_METROLOGY, MONITOR_STATION, ProfileRejected>(),
                    g::seq(
                        g::send::<ETCH_METROLOGY, ETCH_INBOX, FabricationStatus<ETCH_STATUS>>(),
                        g::send::<METROLOGY, MEASURE_FILE, Reading<PROFILE>>(),
                    ),
                ),
            ),
        ),
    );
    let profile = g::seq(
        measure_profile,
        g::seq(
            g::route(
                profile_accepted,
                g::seq(
                    g::seq(profile_rejected, g::seq(etch_rework, remeasure_profile)).roll(),
                    profile_accepted,
                ),
            ),
            g::seq(
                g::send::<METROLOGY, CONTROL_FILE, MeasurementReport<MEASUREMENT_REPORT>>(),
                g::send::<METROLOGY, RIE, MeasurementClosed<ETCH_METROLOGY>>(),
            ),
        ),
    );
    let measurements = g::route(
        g::seq(
            cd,
            g::route(g::seq(thickness, profile), g::seq(profile, thickness)),
        ),
        g::route(
            g::seq(
                thickness,
                g::route(g::seq(cd, profile), g::seq(profile, cd)),
            ),
            g::seq(
                profile,
                g::route(g::seq(cd, thickness), g::seq(thickness, cd)),
            ),
        ),
    );
    let cross_reference = g::seq(
        g::send::<CONTROL_FILE, METROLOGY, CrossReference>(),
        g::seq(
            g::seq(
                g::send::<METROLOGY, MONITOR_STATION, ReserveValidationMonitor>(),
                g::send::<MONITOR_STATION, METROLOGY, Loan<MONITOR>>(),
            ),
            g::send::<METROLOGY, MONITOR, CrossReference>(),
        ),
    );
    let cross_reference_reply = g::seq(
        g::send::<METROLOGY, MONITOR_STATION, Loan<MONITOR>>(),
        g::send::<METROLOGY, CONTROL_FILE, CrossReferenceResult>(),
    );
    let fabrication_status = g::par(
        g::send::<METROLOGY, LITHO_INBOX, FabricationStatus<LITHO_STATUS>>(),
        g::par(
            g::send::<METROLOGY, DEP_INBOX, FabricationStatus<DEP_STATUS>>(),
            g::send::<METROLOGY, ETCH_INBOX, FabricationStatus<ETCH_STATUS>>(),
        ),
    );
    let investigate = g::seq(
        g::send::<CONTROL_FILE, METROLOGY, Investigation>(),
        g::par(
            g::send::<METROLOGY, MONITOR, InvestigationMonitor>(),
            g::send::<METROLOGY, METER, InvestigationMeter>(),
        ),
    );
    let investigation_reply = g::send::<METROLOGY, CONTROL_FILE, InvestigationResult>();
    let investigation_passed = g::seq(
        g::send::<METROLOGY, MONITOR, InvestigationPassed>(),
        investigation_reply,
    );
    let investigation = g::seq(
        investigate,
        g::route(
            investigation_passed,
            g::seq(
                g::seq(
                    g::seq(
                        g::send::<METROLOGY, MONITOR, InvestigationFailed>(),
                        investigation_reply,
                    ),
                    investigate,
                )
                .roll(),
                investigation_passed,
            ),
        ),
    );
    let measure_halt = g::seq(
        g::send::<CONTROL_FILE, METROLOGY, HaltMeasurement>(),
        g::par(
            g::send::<METROLOGY, MONITOR, MeasurementMonitor>(),
            g::send::<METROLOGY, METER, MeasurementMeter>(),
        ),
    );
    let measurement_reply = g::send::<METROLOGY, CONTROL_FILE, HaltMeasurementResult>();
    let measurement_passed = g::seq(
        g::send::<METROLOGY, MONITOR, HaltMeasurementPassed>(),
        measurement_reply,
    );
    let halt_measurement = g::seq(
        measure_halt,
        g::route(
            measurement_passed,
            g::seq(
                g::seq(
                    g::seq(
                        g::send::<METROLOGY, MONITOR, HaltMeasurementFailed>(),
                        measurement_reply,
                    ),
                    measure_halt,
                )
                .roll(),
                measurement_passed,
            ),
        ),
    );
    let hold_investigation_resources = g::seq(
        g::send::<METROLOGY, MONITOR_STATION, ReserveValidationMonitor>(),
        g::send::<MONITOR_STATION, METROLOGY, Loan<MONITOR>>(),
    );
    let investigation_return = g::send::<METROLOGY, MONITOR_STATION, Loan<MONITOR>>();
    let investigate_halt = g::seq(
        g::seq(
            g::send::<METROLOGY, MONITOR, CrossReferenceFailed>(),
            g::seq(cross_reference_reply, fabrication_status),
        ),
        g::seq(
            hold_investigation_resources,
            g::seq(
                g::route(
                    g::seq(investigation, halt_measurement),
                    g::seq(halt_measurement, investigation),
                ),
                g::seq(
                    investigation_return,
                    g::seq(fabrication_status, cross_reference),
                ),
            ),
        ),
    );
    let publish_validation = g::seq(
        g::send::<CONTROL_FILE, METROLOGY, PublishValidation>(),
        g::seq(
            g::par(
                g::send::<METROLOGY, ALIGNER, Confirmation<ALL_VALIDATED>>(),
                g::par(
                    g::send::<METROLOGY, SCANNER, FinishValidation>(),
                    g::par(
                        g::send::<METROLOGY, LITHO_INBOX, FabValidation<LITHO_INBOX>>(),
                        g::par(
                            g::send::<METROLOGY, DEP_INBOX, FabValidation<DEP_INBOX>>(),
                            g::send::<METROLOGY, ETCH_INBOX, FabValidation<ETCH_INBOX>>(),
                        ),
                    ),
                ),
            ),
            g::seq(
                g::send::<METROLOGY, CONTROL_FILE, ValidationPublished>(),
                g::send::<METROLOGY, MONITOR_STATION, MonitoringClosed>(),
            ),
        ),
    );
    let validation_passed = g::seq(
        g::send::<METROLOGY, MONITOR, CrossReferencePassed>(),
        g::seq(cross_reference_reply, publish_validation),
    );
    let validation = g::seq(
        g::seq(fabrication, measurements),
        g::seq(
            cross_reference,
            g::route(
                validation_passed,
                g::seq(investigate_halt.roll(), validation_passed),
            ),
        ),
    );
    let measurement_exit = g::send::<MEASURE_FILE, MEASURE_FILES, FileExit>();
    let control_exit = g::send::<CONTROL_FILE, CONTROL_FILES, FileExit>();
    let deposition_exit = g::send::<DEP_INBOX, DEP_FILES, FileExit>();
    let etch_exit = g::send::<ETCH_INBOX, ETCH_FILES, FileExit>();
    let litho_exit = g::send::<LITHO_INBOX, LITHO_FILES, FileExit>();
    let integration_exit = g::send::<WAFER, ALIGNER, FileExit>();
    g::seq(
        g::par(
            g::send::<ALIGNER, ENGINEER, Loan<WAFER>>(),
            g::par(
                g::send::<MEASURE_FILES, MEASURER, Loan<MEASURE_FILE>>(),
                g::par(
                    g::send::<CONTROL_FILES, CONTROL, Loan<CONTROL_FILE>>(),
                    g::par(
                        g::send::<DEP_FILES, FAB_FILES, Loan<DEP_INBOX>>(),
                        g::par(
                            g::send::<ETCH_FILES, FAB_FILES, Loan<ETCH_INBOX>>(),
                            g::send::<LITHO_FILES, FAB_FILES, Loan<LITHO_INBOX>>(),
                        ),
                    ),
                ),
            ),
        ),
        g::par(
            g::par(
                g::seq(validation, inspections),
                g::route(
                    g::seq(file_metadata::<WAFER, ALIGNER>().roll(), integration_exit),
                    integration_exit,
                ),
            ),
            g::par(
                g::route(
                    g::seq(
                        file_metadata::<MEASURE_FILE, MEASURE_FILES>().roll(),
                        measurement_exit,
                    ),
                    measurement_exit,
                ),
                g::par(
                    g::par(
                        g::route(
                            g::seq(
                                file_metadata::<CONTROL_FILE, CONTROL_FILES>().roll(),
                                control_exit,
                            ),
                            control_exit,
                        ),
                        g::par(
                            g::route(
                                g::seq(
                                    file_metadata::<DEP_INBOX, DEP_FILES>().roll(),
                                    deposition_exit,
                                ),
                                deposition_exit,
                            ),
                            g::par(
                                g::route(
                                    g::seq(
                                        file_metadata::<ETCH_INBOX, ETCH_FILES>().roll(),
                                        etch_exit,
                                    ),
                                    etch_exit,
                                ),
                                g::route(
                                    g::seq(
                                        file_metadata::<LITHO_INBOX, LITHO_FILES>().roll(),
                                        litho_exit,
                                    ),
                                    litho_exit,
                                ),
                            ),
                        ),
                    ),
                    g::par(
                        g::seq(
                            private_io::<ENGINEER, TERMINAL>(),
                            g::send::<ENGINEER, TERMINAL, Exit>(),
                        ),
                        g::par(
                            g::seq(
                                private_io::<MEASURER, MEASURE_TERM>(),
                                g::send::<MEASURER, MEASURE_TERM, Exit>(),
                            ),
                            g::par(
                                g::seq(
                                    private_io::<CONTROL, CONTROL_TERM>(),
                                    g::send::<CONTROL, CONTROL_TERM, Exit>(),
                                ),
                                g::par(
                                    g::seq(
                                        private_io::<DEPOSITOR, DEP_TERM>(),
                                        g::send::<DEPOSITOR, DEP_TERM, Exit>(),
                                    ),
                                    g::par(
                                        g::seq(
                                            private_io::<ETCHER, ETCH_TERM>(),
                                            g::send::<ETCHER, ETCH_TERM, Exit>(),
                                        ),
                                        g::seq(
                                            private_io::<LITHO, LITHO_TERM>(),
                                            g::send::<LITHO, LITHO_TERM, Exit>(),
                                        ),
                                    ),
                                ),
                            ),
                        ),
                    ),
                ),
            ),
        ),
    )
}

#[hibana_runtime::scope]
pub async fn run(path: &str) -> ShellResult<()> {
    let source = choreography();
    let session = SessionId::new(152);
    let scanner_program = project::<SCANNER>(&source);
    let p_aligner = project::<ALIGNER>(&source);
    let p_control = project::<CONTROL>(&source);
    let p_control_file = project::<CONTROL_FILE>(&source);
    let p_control_files = project::<CONTROL_FILES>(&source);
    let p_control_term = project::<CONTROL_TERM>(&source);
    let p_cvd_stage = project::<CVD_STAGE>(&source);
    let p_dep = project::<DEP>(&source);
    let p_depositor = project::<DEPOSITOR>(&source);
    let p_dep_files = project::<DEP_FILES>(&source);
    let p_dep_inbox = project::<DEP_INBOX>(&source);
    let p_dep_term = project::<DEP_TERM>(&source);
    let p_engineer = project::<ENGINEER>(&source);
    let p_etcher = project::<ETCHER>(&source);
    let p_etch_files = project::<ETCH_FILES>(&source);
    let p_etch_inbox = project::<ETCH_INBOX>(&source);
    let p_etch_operator = project::<ETCH_OPERATOR>(&source);
    let p_etch_power = project::<ETCH_POWER>(&source);
    let p_etch_term = project::<ETCH_TERM>(&source);
    let p_fab_files = project::<FAB_FILES>(&source);
    let p_litho = project::<LITHO>(&source);
    let p_litho_files = project::<LITHO_FILES>(&source);
    let p_litho_inbox = project::<LITHO_INBOX>(&source);
    let p_litho_term = project::<LITHO_TERM>(&source);
    let p_measurer = project::<MEASURER>(&source);
    let p_measure_file = project::<MEASURE_FILE>(&source);
    let p_measure_files = project::<MEASURE_FILES>(&source);
    let p_measure_term = project::<MEASURE_TERM>(&source);
    let p_meter = project::<METER>(&source);
    let p_metrology = project::<METROLOGY>(&source);
    let p_cd_metrology = project::<CD_METROLOGY>(&source);
    let p_film_metrology = project::<FILM_METROLOGY>(&source);
    let p_etch_metrology = project::<ETCH_METROLOGY>(&source);
    let p_monitor = project::<MONITOR>(&source);
    let p_monitor_station = project::<MONITOR_STATION>(&source);
    let p_rie = project::<RIE>(&source);
    let p_stage = project::<STAGE>(&source);
    let p_stepper = project::<STEPPER>(&source);
    let p_terminal = project::<TERMINAL>(&source);
    let p_wafer = project::<WAFER>(&source);
    let programs = [
        rows(&p_aligner),
        rows(&p_control),
        rows(&p_control_file),
        rows(&p_control_files),
        rows(&p_control_term),
        rows(&p_cvd_stage),
        rows(&p_dep),
        rows(&p_depositor),
        rows(&p_dep_files),
        rows(&p_dep_inbox),
        rows(&p_dep_term),
        rows(&p_engineer),
        rows(&p_etcher),
        rows(&p_etch_files),
        rows(&p_etch_inbox),
        rows(&p_etch_operator),
        rows(&p_etch_power),
        rows(&p_etch_term),
        rows(&p_fab_files),
        rows(&p_litho),
        rows(&p_litho_files),
        rows(&p_litho_inbox),
        rows(&p_litho_term),
        rows(&p_measurer),
        rows(&p_measure_file),
        rows(&p_measure_files),
        rows(&p_measure_term),
        rows(&p_meter),
        rows(&p_metrology),
        rows(&p_cd_metrology),
        rows(&p_film_metrology),
        rows(&p_etch_metrology),
        rows(&p_monitor),
        rows(&p_monitor_station),
        rows(&p_rie),
        rows(&scanner_program),
        rows(&p_stage),
        rows(&p_stepper),
        rows(&p_terminal),
        rows(&p_wafer),
    ];
    let projection = json!({
        "type": "compiled_projection",
        "format_version": 1,
        "task": "15H",
        "session": session.raw(),
        "programs": programs.as_slice(),
    });
    if path == "--projection" {
        println!("{projection}");
        return Ok(());
    }

    let module = std::fs::read(path)?;
    let [
        stepper_file,
        deposition_file,
        etch_file,
        overlay_mount,
        overlay_measure,
        film_check,
        etch_check,
    ] = [
        (
            b"service/run_stepper_exposure/contamination_scan".as_slice(),
            5u8,
        ),
        (b"service/run_deposition/contamination_scan".as_slice(), 6),
        (b"service/run_etch_process/contamination_scan".as_slice(), 7),
        (
            b"service/run_stepper_exposure/overlay_alignment".as_slice(),
            8,
        ),
        (
            b"service/run_metrology_measurement/overlay_alignment".as_slice(),
            9,
        ),
        (
            b"service/run_deposition/film_integrity_check".as_slice(),
            10,
        ),
        (
            b"service/run_etch_process/etch_uniformity_check".as_slice(),
            11,
        ),
    ]
    .map(|(path, fd)| {
        ChoreoFsObject::read_write(
            path,
            ObjectId(u32::from(fd)),
            FdSpec::new(fd, 66),
            b"",
            FdBinding {
                read: Some(FdReadRow::Base),
                write: Some(FdWriteRow::Object),
                readdir: None,
            },
        )
    });
    let objects = [
        ChoreoFsObject::readable(
            b"service/all_validated",
            ObjectId(4),
            FdSpec::new(4, 2),
            b"",
            FdBinding::read(FdReadRow::Base),
        ),
        stepper_file,
        deposition_file,
        etch_file,
        overlay_mount,
        overlay_measure,
        film_check,
        etch_check,
        ChoreoFsObject::writable(
            b"service/lot_disposition",
            ObjectId(12),
            FdSpec::new(12, 64),
            FdBinding::write(FdWriteRow::Object),
        ),
    ];
    let [cd_file, thickness_file, profile_file] = [
        (
            b"service/run_metrology_measurement/cd_measurement".as_slice(),
            4u8,
        ),
        (
            b"service/run_metrology_measurement/thickness_measurement".as_slice(),
            5,
        ),
        (
            b"service/run_metrology_measurement/profile_measurement".as_slice(),
            6,
        ),
    ]
    .map(|(path, fd)| {
        ChoreoFsObject::read_write(
            path,
            ObjectId(u32::from(fd)),
            FdSpec::new(fd, 66),
            b"",
            FdBinding {
                read: Some(FdReadRow::Base),
                write: Some(FdWriteRow::Object),
                readdir: None,
            },
        )
    });
    let measurement_files = [
        cd_file,
        thickness_file,
        profile_file,
        ChoreoFsObject::readable(
            b"service/replacement_evidence",
            ObjectId(7),
            FdSpec::new(7, 2),
            b"",
            FdBinding::read(FdReadRow::Base),
        ),
    ];
    let control_files = [
        ChoreoFsObject::readable(
            b"service/measurement_reports",
            ObjectId(4),
            FdSpec::new(4, 2),
            b"",
            FdBinding::read(FdReadRow::Base),
        ),
        ChoreoFsObject::read_write(
            b"service/check_monitoring/cross_reference",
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
            b"service/all_validated",
            ObjectId(6),
            FdSpec::new(6, 64),
            FdBinding::write(FdWriteRow::Object),
        ),
        ChoreoFsObject::read_write(
            b"service/check_monitoring/yield_investigation",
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
            b"service/run_metrology_measurement/yield_halt_measurement",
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
    let deposition_files = [
        (b"service/run_deposition/cvd_growth".as_slice(), 4u8),
        (b"service/check_monitoring/deposition_rate".as_slice(), 5),
        (
            b"service/run_stepper_exposure/read_alignment_sensors".as_slice(),
            6,
        ),
        (
            b"service/run_metrology_measurement/thickness_verification".as_slice(),
            9,
        ),
        (
            b"service/run_stepper_exposure/read_reference_datum".as_slice(),
            10,
        ),
    ]
    .map(|(path, fd)| {
        ChoreoFsObject::read_write(
            path,
            ObjectId(u32::from(fd)),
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
        ChoreoFsObject::readable(
            b"service/process_validation",
            ObjectId(7),
            FdSpec::new(7, 2),
            b"",
            FdBinding::read(FdReadRow::Base),
        ),
        ChoreoFsObject::readable(
            b"service/lot_disposition",
            ObjectId(8),
            FdSpec::new(8, 2),
            b"",
            FdBinding::read(FdReadRow::Base),
        ),
        deposition_files[3],
        deposition_files[4],
        ChoreoFsObject::readable(
            b"service/yield_status",
            ObjectId(11),
            FdSpec::new(11, 2),
            b"",
            FdBinding::read(FdReadRow::Base),
        ),
    ];
    let etch_files = [
        (
            b"service/run_etch_process/reactive_ion_etch".as_slice(),
            4u8,
        ),
        (b"service/check_monitoring/etch_rate".as_slice(), 5),
        (
            b"service/run_deposition/read_film_stress_sensors".as_slice(),
            6,
        ),
    ]
    .map(|(path, fd)| {
        ChoreoFsObject::read_write(
            path,
            ObjectId(u32::from(fd)),
            FdSpec::new(fd, 66),
            b"",
            FdBinding {
                read: Some(FdReadRow::Base),
                write: Some(FdWriteRow::Object),
                readdir: None,
            },
        )
    });
    let etch_files = [
        etch_files[0],
        etch_files[1],
        etch_files[2],
        ChoreoFsObject::readable(
            b"service/process_validation",
            ObjectId(7),
            FdSpec::new(7, 2),
            b"",
            FdBinding::read(FdReadRow::Base),
        ),
        ChoreoFsObject::readable(
            b"service/lot_disposition",
            ObjectId(8),
            FdSpec::new(8, 2),
            b"",
            FdBinding::read(FdReadRow::Base),
        ),
        ChoreoFsObject::readable(
            b"service/yield_status",
            ObjectId(9),
            FdSpec::new(9, 2),
            b"",
            FdBinding::read(FdReadRow::Base),
        ),
    ];
    let lithography_files = [
        (
            b"service/run_stepper_exposure/photo_exposure".as_slice(),
            4u8,
        ),
        (b"service/check_monitoring/exposure_dose".as_slice(), 5),
        (
            b"service/run_etch_process/read_etch_profile_sensors".as_slice(),
            6,
        ),
        (
            b"service/run_etch_process/pattern_transfer_etch".as_slice(),
            7,
        ),
        (b"service/check_monitoring/etch_endpoint".as_slice(), 8),
        (
            b"service/run_metrology_measurement/cd_measurement".as_slice(),
            11,
        ),
    ]
    .map(|(path, fd)| {
        ChoreoFsObject::read_write(
            path,
            ObjectId(u32::from(fd)),
            FdSpec::new(fd, 66),
            b"",
            FdBinding {
                read: Some(FdReadRow::Base),
                write: Some(FdWriteRow::Object),
                readdir: None,
            },
        )
    });
    let lithography_files = [
        lithography_files[0],
        lithography_files[1],
        lithography_files[2],
        lithography_files[3],
        lithography_files[4],
        ChoreoFsObject::readable(
            b"service/process_validation",
            ObjectId(9),
            FdSpec::new(9, 2),
            b"",
            FdBinding::read(FdReadRow::Base),
        ),
        ChoreoFsObject::readable(
            b"service/lot_disposition",
            ObjectId(10),
            FdSpec::new(10, 2),
            b"",
            FdBinding::read(FdReadRow::Base),
        ),
        lithography_files[5],
        ChoreoFsObject::readable(
            b"service/yield_status",
            ObjectId(12),
            FdSpec::new(12, 2),
            b"",
            FdBinding::read(FdReadRow::Base),
        ),
    ];
    let (
        mut connection,
        mut io,
        [
            terminal,
            measure_term,
            control_term,
            depo_term,
            etch_term,
            litho_term,
        ],
    ) = Bus::open(
        [
            "INTEGRATION_ENGINEER",
            "METROLOGY_ENGINEER",
            "PROCESS_CONTROLLER",
            "DEPOSITOR",
            "ETCHER",
            "LITHOGRAPHER",
        ],
        [
            WAFER,
            STAGE,
            CVD_STAGE,
            RIE,
            MONITOR,
            MEASURE_FILE,
            CONTROL_FILE,
            DEP_INBOX,
            ETCH_INBOX,
            ETCH_POWER,
            LITHO_INBOX,
            METER,
            CD_METROLOGY,
            FILM_METROLOGY,
            ETCH_METROLOGY,
        ]
        .map(|role| (session, role)),
    );
    let (bus, simulator) = connection.split();
    let [
        integration_read,
        metrology_read,
        control_read,
        deposition_read,
        etch_read,
        lithography_read,
    ] = [
        &terminal,
        &measure_term,
        &control_term,
        &depo_term,
        &etch_term,
        &litho_term,
    ]
    .map(|terminal| terminal.read_interrupt(bus));
    bus.projected(projection);
    let observe = |event| bus.capture(event);
    let mut slab = vec![0; 1024 * 1024];
    let mut storage = SessionKitStorage::uninit();
    let rv = storage.init().rendezvous(&mut slab, &bus.transport)?;
    rv.observe(&observe);
    let producer = rv.tap();
    let result = hibana_runtime::race(
        async {
            let mut fab = rv.enter(session, &p_fab_files)?;
            let [mut deposition_mount, mut etch_mount, mut lithography_mount] = fab.par()?;
            async {
                let mut peer = rv.enter(session, &p_monitor_station)?;
                let mut monitor = rv.enter(session, &p_monitor)?;
                loop {
                    let request = peer.offer().await?;
                    match request.label() {
                        MONITOR_STATION => {
                            request.recv::<ReserveInstrument<MONITOR_STATION>>().await?;
                        }
                        ReserveDoseMonitor::LOGICAL_LABEL => {
                            request.recv::<ReserveDoseMonitor>().await?;
                        }
                        ReserveEtchMonitor::LOGICAL_LABEL => {
                            request.recv::<ReserveEtchMonitor>().await?;
                        }
                        ReserveValidationMonitor::LOGICAL_LABEL => {
                            request.recv::<ReserveValidationMonitor>().await?;
                        }
                        CdAccepted::LOGICAL_LABEL => {
                            request.recv::<CdAccepted>().await?;
                            continue;
                        }
                        CdRejected::LOGICAL_LABEL => {
                            request.recv::<CdRejected>().await?;
                            continue;
                        }
                        ThicknessAccepted::LOGICAL_LABEL => {
                            request.recv::<ThicknessAccepted>().await?;
                            continue;
                        }
                        ThicknessRejected::LOGICAL_LABEL => {
                            request.recv::<ThicknessRejected>().await?;
                            continue;
                        }
                        ProfileAccepted::LOGICAL_LABEL => {
                            request.recv::<ProfileAccepted>().await?;
                            continue;
                        }
                        ProfileRejected::LOGICAL_LABEL => {
                            request.recv::<ProfileRejected>().await?;
                            continue;
                        }
                        MonitoringClosed::LOGICAL_LABEL => {
                            request.recv::<MonitoringClosed>().await?;
                            break;
                        }
                        _ => return Err(ShellError::message("unexpected monitoring request")),
                    }
                    peer.send::<Loan<MONITOR>>(monitor).await?;
                    let returned = peer.offer().await?;
                    monitor = match returned.label() {
                        ReturnedAfterSuccess::<MONITOR>::LOGICAL_LABEL => {
                            returned.recv::<ReturnedAfterSuccess<MONITOR>>().await?
                        }
                        ReturnedForRetry::<MONITOR>::LOGICAL_LABEL => {
                            returned.recv::<ReturnedForRetry<MONITOR>>().await?
                        }
                        _ => returned.recv::<Loan<MONITOR>>().await?,
                    };
                }
            };
            async {
                let mut file_owner = rv.enter(session, &p_litho_files)?;
                let file = rv.enter(session, &p_litho_inbox)?;
                localside::file_metadata::run(&mut file_owner, file, lithography_files).await?;
            };
            async {
                let mut term = rv.enter(session, &p_litho_term)?;
                localside::private_io::run(
                    &mut term,
                    PrivateFs::new(litho_term, bus, &lithography_files),
                )
                .await?;
            };
            async {
                let lithographer = rv.enter(session, &p_litho)?;
                let file = lithography_mount.recv::<Loan<LITHO_INBOX>>().await?;
                let [
                    mut expose,
                    mut exposed,
                    mut dose,
                    mut dosed,
                    mut profile,
                    mut profiled,
                    mut pattern,
                    mut patterned,
                    mut inspect,
                    mut inspected,
                ] = [(); 10].map(|_| vec![0; 4096]);
                let [
                    mut validation,
                    mut disposition,
                    mut final_cd,
                    mut final_cd_result,
                ] = [(); 4].map(|_| vec![0; 4096]);
                let mut status_result = vec![0; 4096];
                let file = ChoreoFsFile::new(lithography_files[0], file)
                    .write_as::<Expose>(&mut expose)
                    .read_as::<Exposed>(&mut exposed)
                    .file(lithography_files[1])?
                    .write_as::<Dose>(&mut dose)
                    .read_as::<Dosed>(&mut dosed)
                    .file(lithography_files[2])?
                    .write_as::<ReadProfile>(&mut profile)
                    .read_as::<ReadProfileResult>(&mut profiled)
                    .file(lithography_files[3])?
                    .write_as::<PatternEtch>(&mut pattern)
                    .read_as::<PatternResult>(&mut patterned)
                    .file(lithography_files[4])?
                    .write_as::<InspectPattern>(&mut inspect)
                    .read_as::<PatternInspection>(&mut inspected)
                    .file(lithography_files[5])?
                    .read_as::<FabValidation<LITHO_INBOX>>(&mut validation)
                    .file(lithography_files[6])?
                    .read_as::<LotDisposition<LITHO_INBOX>>(&mut disposition)
                    .file(lithography_files[7])?
                    .write_as::<Dimension<FINAL_CD>>(&mut final_cd)
                    .read_as::<Reading<FINAL_CD>>(&mut final_cd_result)
                    .file(lithography_files[8])?
                    .read_as::<FabricationStatus<LITHO_STATUS>>(&mut status_result);
                let mounts = ChoreoFsFiles::new(lithographer).file(file)?;
                let mut memory = vec![0; GUEST_MEMORY_BYTES];
                let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
                let guest = storage.init(&module, GuestMemory::new(&mut memory), mounts)?;
                let (exit, mounts) = guest.run_with_read_interrupt(lithography_read).await?;
                let status = exit.status() as i32;
                let (mut lithographer, (file, ())) = mounts.into_parts();
                file.into_endpoint().send::<FileExit>(&status).await?;
                lithographer.send::<Exit>(&status).await?;
                assert_eq!(status, 0);
            };
            async {
                let mut file_owner = rv.enter(session, &p_etch_files)?;
                let file = rv.enter(session, &p_etch_inbox)?;
                localside::file_metadata::run(&mut file_owner, file, etch_files).await?;
            };
            async {
                let mut term = rv.enter(session, &p_etch_term)?;
                localside::private_io::run(&mut term, PrivateFs::new(etch_term, bus, &etch_files))
                    .await?;
            };
            async {
                let etcher = rv.enter(session, &p_etcher)?;
                let file = etch_mount.recv::<Loan<ETCH_INBOX>>().await?;
                let [
                    mut etch,
                    mut etched,
                    mut rate,
                    mut rated,
                    mut stress,
                    mut stressed,
                ] = [(); 6].map(|_| vec![0; 4096]);
                let [mut validation, mut disposition] = [(); 2].map(|_| vec![0; 4096]);
                let mut status_result = vec![0; 4096];
                let file = ChoreoFsFile::new(etch_files[0], file)
                    .write_as::<ReactiveEtch>(&mut etch)
                    .read_as::<EtchResult>(&mut etched)
                    .file(etch_files[1])?
                    .write_as::<EtchRate>(&mut rate)
                    .read_as::<EtchRated>(&mut rated)
                    .file(etch_files[2])?
                    .write_as::<Stress>(&mut stress)
                    .read_as::<StressReading>(&mut stressed)
                    .file(etch_files[3])?
                    .read_as::<FabValidation<ETCH_INBOX>>(&mut validation)
                    .file(etch_files[4])?
                    .read_as::<LotDisposition<ETCH_INBOX>>(&mut disposition)
                    .file(etch_files[5])?
                    .read_as::<FabricationStatus<ETCH_STATUS>>(&mut status_result);
                let mounts = ChoreoFsFiles::new(etcher).file(file)?;
                let mut memory = vec![0; GUEST_MEMORY_BYTES];
                let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
                let guest = storage.init(&module, GuestMemory::new(&mut memory), mounts)?;
                let (exit, mounts) = guest.run_with_read_interrupt(etch_read).await?;
                let status = exit.status() as i32;
                let (mut etcher, (file, ())) = mounts.into_parts();
                file.into_endpoint().send::<FileExit>(&status).await?;
                etcher.send::<Exit>(&status).await?;
                assert_eq!(status, 0);
            };
            async {
                let mut file_owner = rv.enter(session, &p_dep_files)?;
                let file = rv.enter(session, &p_dep_inbox)?;
                localside::file_metadata::run(&mut file_owner, file, deposition_files).await?;
            };
            async {
                let mut term = rv.enter(session, &p_dep_term)?;
                localside::private_io::run(
                    &mut term,
                    PrivateFs::new(depo_term, bus, &deposition_files),
                )
                .await?;
            };
            async {
                let depositor = rv.enter(session, &p_depositor)?;
                let file = deposition_mount.recv::<Loan<DEP_INBOX>>().await?;
                let [
                    mut growth,
                    mut grown,
                    mut rate,
                    mut rated,
                    mut alignment,
                    mut aligned,
                ] = [(); 6].map(|_| vec![0; 4096]);
                let [
                    mut validation,
                    mut disposition,
                    mut verification,
                    mut verification_result,
                    mut datum,
                    mut datum_result,
                ] = [(); 6].map(|_| vec![0; 4096]);
                let mut status_result = vec![0; 4096];
                let file = ChoreoFsFile::new(deposition_files[0], file)
                    .write_as::<Growth>(&mut growth)
                    .read_as::<Grown>(&mut grown)
                    .file(deposition_files[1])?
                    .write_as::<Rate>(&mut rate)
                    .read_as::<RateResult>(&mut rated)
                    .file(deposition_files[2])?
                    .write_as::<Alignment>(&mut alignment)
                    .read_as::<Aligned>(&mut aligned)
                    .file(deposition_files[3])?
                    .read_as::<FabValidation<DEP_INBOX>>(&mut validation)
                    .file(deposition_files[4])?
                    .read_as::<LotDisposition<DEP_INBOX>>(&mut disposition)
                    .file(deposition_files[5])?
                    .write_as::<Dimension<THICKNESS_VERIFICATION>>(&mut verification)
                    .read_as::<Reading<THICKNESS_VERIFICATION>>(&mut verification_result)
                    .file(deposition_files[6])?
                    .write_as::<Dimension<REFERENCE_DATUM>>(&mut datum)
                    .read_as::<Reading<REFERENCE_DATUM>>(&mut datum_result)
                    .file(deposition_files[7])?
                    .read_as::<FabricationStatus<DEP_STATUS>>(&mut status_result);
                let mounts = ChoreoFsFiles::new(depositor).file(file)?;
                let mut memory = vec![0; GUEST_MEMORY_BYTES];
                let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
                let guest = storage.init(&module, GuestMemory::new(&mut memory), mounts)?;
                let (exit, mounts) = guest.run_with_read_interrupt(deposition_read).await?;
                let status = exit.status() as i32;
                let (mut depositor, (file, ())) = mounts.into_parts();
                file.into_endpoint().send::<FileExit>(&status).await?;
                depositor.send::<Exit>(&status).await?;
                assert_eq!(status, 0);
            };
            async {
                let mut file_owner = rv.enter(session, &p_measure_files)?;
                let file = rv.enter(session, &p_measure_file)?;
                localside::file_metadata::run(&mut file_owner, file, measurement_files).await?;
            };
            async {
                let mut term = rv.enter(session, &p_measure_term)?;
                localside::private_io::run(
                    &mut term,
                    PrivateFs::new(measure_term, bus, &measurement_files),
                )
                .await?;
            };
            async {
                let mut measurer = rv.enter(session, &p_measurer)?;
                let file = measurer.recv::<Loan<MEASURE_FILE>>().await?;
                let [
                    mut cd,
                    mut cd_result,
                    mut thickness,
                    mut thickness_result,
                    mut profile,
                    mut profile_result,
                    mut replacement_evidence,
                ] = [(); 7].map(|_| vec![0; 4096]);
                let file = ChoreoFsFile::new(measurement_files[0], file)
                    .write_as::<Dimension<CD>>(&mut cd)
                    .read_as::<Reading<CD>>(&mut cd_result)
                    .file(measurement_files[1])?
                    .write_as::<Dimension<THICKNESS>>(&mut thickness)
                    .read_as::<Reading<THICKNESS>>(&mut thickness_result)
                    .file(measurement_files[2])?
                    .write_as::<Dimension<PROFILE>>(&mut profile)
                    .read_as::<Reading<PROFILE>>(&mut profile_result)
                    .file(measurement_files[3])?
                    .read_as::<ReplacementEvidence>(&mut replacement_evidence);
                let mounts = ChoreoFsFiles::new(measurer).file(file)?;
                let mut memory = vec![0; GUEST_MEMORY_BYTES];
                let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
                let guest = storage.init(&module, GuestMemory::new(&mut memory), mounts)?;
                let (exit, mounts) = guest.run_with_read_interrupt(metrology_read).await?;
                let status = exit.status() as i32;
                let (mut measurer, (file, ())) = mounts.into_parts();
                file.into_endpoint().send::<FileExit>(&status).await?;
                measurer.send::<Exit>(&status).await?;
                assert_eq!(status, 0);
            };
            async {
                let mut metrology = rv.enter(session, &p_metrology)?;
                let mut meter = rv.enter(session, &p_meter)?;
                let mut receipts = [0; 3];
                for receipt in &mut receipts {
                    let request = metrology.offer().await?;
                    let measurement = match request.label() {
                        CD => {
                            let mut cd_metrology = rv.enter(session, &p_cd_metrology)?;
                            let mut measurement =
                                simulator.apply(request.recv::<Dimension<CD>>().await?);
                            cd_metrology.send::<ConfirmLithography>(&()).await?;
                            let mut evidence =
                                cd_metrology.recv::<LithographyReady>().await?.to_vec();
                            loop {
                                let calibration = super::decode(&evidence)?;
                                let result = measurement.await?;
                                let receipt = &calibration["data"]["receipt"];
                                if !result["data"]["inputs"].as_array().is_some_and(|inputs| {
                                    receipt.is_u64() && inputs.contains(receipt)
                                }) {
                                    return Err(ShellError::message(
                                        "measurement did not use the received pattern inspection",
                                    ));
                                }
                                let bytes = encode(&result)?;
                                if result["success"] == true {
                                    let decision = ReviewReply::from_bytes(&bytes)?;
                                    cd_metrology.send::<CdAccepted>(&decision).await?;
                                    cd_metrology.send::<CdAccepted>(&decision).await?;
                                    cd_metrology.send::<CdAccepted>(&decision).await?;
                                    cd_metrology.send::<CdAccepted>(&decision).await?;
                                    cd_metrology
                                        .send::<FabricationStatus<LITHO_STATUS>>(&bytes.as_slice())
                                        .await?;
                                    metrology.send::<Reading<CD>>(&bytes.as_slice()).await?;
                                    metrology
                                        .send::<MeasurementReport<MEASUREMENT_REPORT>>(
                                            &bytes.as_slice().try_into()?,
                                        )
                                        .await?;
                                    metrology
                                        .send::<MeasurementClosed<CD_METROLOGY>>(cd_metrology)
                                        .await?;
                                    break result;
                                }
                                let decision = ReviewReply::from_bytes(&bytes)?;
                                cd_metrology.send::<CdRejected>(&decision).await?;
                                cd_metrology.send::<CdRejected>(&decision).await?;
                                cd_metrology.send::<CdRejected>(&decision).await?;
                                cd_metrology.send::<CdRejected>(&decision).await?;
                                cd_metrology
                                    .send::<FabricationStatus<LITHO_STATUS>>(&bytes.as_slice())
                                    .await?;
                                metrology.send::<Reading<CD>>(&bytes.as_slice()).await?;
                                cd_metrology.send::<ConfirmLithography>(&()).await?;
                                evidence = cd_metrology.recv::<LithographyReady>().await?.to_vec();
                                metrology
                                    .send::<ReplacementEvidence>(&evidence.as_slice())
                                    .await?;
                                measurement =
                                    simulator.apply(metrology.recv::<Dimension<CD>>().await?);
                            }
                        }
                        THICKNESS => {
                            let mut film_metrology = rv.enter(session, &p_film_metrology)?;
                            let mut measurement =
                                simulator.apply(request.recv::<Dimension<THICKNESS>>().await?);
                            film_metrology.send::<ConfirmDeposition>(&()).await?;
                            let mut evidence =
                                film_metrology.recv::<DepositionReady>().await?.to_vec();
                            loop {
                                let calibration = super::decode(&evidence)?;
                                let result = measurement.await?;
                                let receipt = &calibration["data"]["receipt"];
                                if !result["data"]["inputs"].as_array().is_some_and(|inputs| {
                                    receipt.is_u64() && inputs.contains(receipt)
                                }) {
                                    return Err(ShellError::message(
                                        "measurement did not use the received calibration",
                                    ));
                                }
                                let bytes = encode(&result)?;
                                if result["success"] == true {
                                    let decision = ReviewReply::from_bytes(&bytes)?;
                                    film_metrology.send::<ThicknessAccepted>(&decision).await?;
                                    film_metrology.send::<ThicknessAccepted>(&decision).await?;
                                    film_metrology.send::<ThicknessAccepted>(&decision).await?;
                                    film_metrology
                                        .send::<FabricationStatus<DEP_STATUS>>(&bytes.as_slice())
                                        .await?;
                                    metrology
                                        .send::<Reading<THICKNESS>>(&bytes.as_slice())
                                        .await?;
                                    metrology
                                        .send::<MeasurementReport<MEASUREMENT_REPORT>>(
                                            &bytes.as_slice().try_into()?,
                                        )
                                        .await?;
                                    metrology
                                        .send::<MeasurementClosed<FILM_METROLOGY>>(film_metrology)
                                        .await?;
                                    break result;
                                }
                                let decision = ReviewReply::from_bytes(&bytes)?;
                                film_metrology.send::<ThicknessRejected>(&decision).await?;
                                film_metrology.send::<ThicknessRejected>(&decision).await?;
                                film_metrology.send::<ThicknessRejected>(&decision).await?;
                                film_metrology
                                    .send::<FabricationStatus<DEP_STATUS>>(&bytes.as_slice())
                                    .await?;
                                metrology
                                    .send::<Reading<THICKNESS>>(&bytes.as_slice())
                                    .await?;
                                film_metrology.send::<ConfirmDeposition>(&()).await?;
                                evidence = film_metrology.recv::<DepositionReady>().await?.to_vec();
                                metrology
                                    .send::<ReplacementEvidence>(&evidence.as_slice())
                                    .await?;
                                measurement = simulator
                                    .apply(metrology.recv::<Dimension<THICKNESS>>().await?);
                            }
                        }
                        PROFILE => {
                            let mut etch_metrology = rv.enter(session, &p_etch_metrology)?;
                            let mut measurement =
                                simulator.apply(request.recv::<Dimension<PROFILE>>().await?);
                            etch_metrology.send::<ConfirmEtch>(&()).await?;
                            let mut evidence = etch_metrology.recv::<EtchReady>().await?.to_vec();
                            loop {
                                let calibration = super::decode(&evidence)?;
                                let result = measurement.await?;
                                let receipt = &calibration["data"]["receipt"];
                                if !result["data"]["inputs"].as_array().is_some_and(|inputs| {
                                    receipt.is_u64() && inputs.contains(receipt)
                                }) {
                                    return Err(ShellError::message(
                                        "measurement did not use the received stress reading",
                                    ));
                                }
                                let bytes = encode(&result)?;
                                if result["success"] == true {
                                    let decision = ReviewReply::from_bytes(&bytes)?;
                                    etch_metrology.send::<ProfileAccepted>(&decision).await?;
                                    etch_metrology.send::<ProfileAccepted>(&decision).await?;
                                    etch_metrology.send::<ProfileAccepted>(&decision).await?;
                                    etch_metrology.send::<ProfileAccepted>(&decision).await?;
                                    etch_metrology
                                        .send::<FabricationStatus<ETCH_STATUS>>(&bytes.as_slice())
                                        .await?;
                                    metrology
                                        .send::<Reading<PROFILE>>(&bytes.as_slice())
                                        .await?;
                                    metrology
                                        .send::<MeasurementReport<MEASUREMENT_REPORT>>(
                                            &bytes.as_slice().try_into()?,
                                        )
                                        .await?;
                                    metrology
                                        .send::<MeasurementClosed<ETCH_METROLOGY>>(etch_metrology)
                                        .await?;
                                    break result;
                                }
                                let decision = ReviewReply::from_bytes(&bytes)?;
                                etch_metrology.send::<ProfileRejected>(&decision).await?;
                                etch_metrology.send::<ProfileRejected>(&decision).await?;
                                etch_metrology.send::<ProfileRejected>(&decision).await?;
                                etch_metrology.send::<ProfileRejected>(&decision).await?;
                                etch_metrology
                                    .send::<FabricationStatus<ETCH_STATUS>>(&bytes.as_slice())
                                    .await?;
                                metrology
                                    .send::<Reading<PROFILE>>(&bytes.as_slice())
                                    .await?;
                                etch_metrology.send::<ConfirmEtch>(&()).await?;
                                evidence = etch_metrology.recv::<EtchReady>().await?.to_vec();
                                metrology
                                    .send::<ReplacementEvidence>(&evidence.as_slice())
                                    .await?;
                                measurement =
                                    simulator.apply(metrology.recv::<Dimension<PROFILE>>().await?);
                            }
                        }
                        _ => return Err(ShellError::message("unexpected metrology request")),
                    };
                    *receipt = measurement["data"]["receipt"].as_u64().ok_or_else(|| {
                        ShellError::message("measurement did not return a receipt")
                    })?;
                }
                let validated = loop {
                    let request =
                        ResourceReceipt::retain(metrology.recv::<CrossReference>().await?);
                    metrology.send::<ReserveValidationMonitor>(&()).await?;
                    let mut monitor = metrology.recv::<Loan<MONITOR>>().await?;
                    metrology
                        .send::<CrossReference>(&request.as_bytes().try_into()?)
                        .await?;
                    let checked = simulator
                        .apply_resources([request, monitor.recv::<CrossReference>().await?.into()])
                        .await?;
                    let result = encode(&checked)?;
                    if checked["success"] == true {
                        let complete = checked["data"]["inputs"].as_array().is_some_and(|inputs| {
                            inputs.len() == 3
                                && receipts.iter().all(|&receipt| {
                                    inputs.iter().any(|input| input.as_u64() == Some(receipt))
                                })
                        });
                        if !complete {
                            return Err(ShellError::message(
                                "cross-reference did not validate the three received reports",
                            ));
                        }
                        metrology
                            .send::<CrossReferencePassed>(&ReviewReply::from_bytes(&result)?)
                            .await?;
                        monitor.recv::<CrossReferencePassed>().await?;
                        metrology.send::<Loan<MONITOR>>(monitor).await?;
                        metrology
                            .send::<CrossReferenceResult>(&result.as_slice())
                            .await?;
                        break result;
                    }
                    metrology
                        .send::<CrossReferenceFailed>(&ReviewReply::from_bytes(&result)?)
                        .await?;
                    monitor.recv::<CrossReferenceFailed>().await?;
                    metrology.send::<Loan<MONITOR>>(monitor).await?;
                    metrology
                        .send::<CrossReferenceResult>(&result.as_slice())
                        .await?;
                    let halted =
                        encode(&serde_json::json!({"kind": "halt", "cross_reference": checked}))?;
                    metrology
                        .send::<FabricationStatus<LITHO_STATUS>>(&halted.as_slice())
                        .await?;
                    metrology
                        .send::<FabricationStatus<DEP_STATUS>>(&halted.as_slice())
                        .await?;
                    metrology
                        .send::<FabricationStatus<ETCH_STATUS>>(&halted.as_slice())
                        .await?;

                    metrology.send::<ReserveValidationMonitor>(&()).await?;
                    let mut monitor = metrology.recv::<Loan<MONITOR>>().await?;
                    let mut readings = Vec::with_capacity(2);
                    for _ in [(); 2] {
                        let reading = loop {
                            let request = metrology.offer().await?;
                            let reading = match request.label() {
                                YIELD_INVESTIGATION => {
                                    let arguments = request
                                        .recv::<Investigation>()
                                        .await?
                                        .as_bytes()
                                        .try_into()?;
                                    metrology.send::<InvestigationMonitor>(&arguments).await?;
                                    metrology.send::<InvestigationMeter>(&arguments).await?;
                                    let reading = simulator
                                        .apply_resources([
                                            monitor.recv::<InvestigationMonitor>().await?.into(),
                                            meter.recv::<InvestigationMeter>().await?.into(),
                                        ])
                                        .await?;
                                    let result = encode(&reading)?;
                                    if reading["success"] == true {
                                        metrology
                                            .send::<InvestigationPassed>(&ReviewReply::from_bytes(
                                                &result,
                                            )?)
                                            .await?;
                                        monitor.recv::<InvestigationPassed>().await?;
                                    } else {
                                        metrology
                                            .send::<InvestigationFailed>(&ReviewReply::from_bytes(
                                                &result,
                                            )?)
                                            .await?;
                                        monitor.recv::<InvestigationFailed>().await?;
                                    }
                                    metrology
                                        .send::<InvestigationResult>(&result.as_slice())
                                        .await?;
                                    reading
                                }
                                YIELD_MEASUREMENT => {
                                    let arguments = request
                                        .recv::<HaltMeasurement>()
                                        .await?
                                        .as_bytes()
                                        .try_into()?;
                                    metrology.send::<MeasurementMonitor>(&arguments).await?;
                                    metrology.send::<MeasurementMeter>(&arguments).await?;
                                    let reading = simulator
                                        .apply_resources([
                                            monitor.recv::<MeasurementMonitor>().await?.into(),
                                            meter.recv::<MeasurementMeter>().await?.into(),
                                        ])
                                        .await?;
                                    let result = encode(&reading)?;
                                    if reading["success"] == true {
                                        metrology
                                            .send::<HaltMeasurementPassed>(
                                                &ReviewReply::from_bytes(&result)?,
                                            )
                                            .await?;
                                        monitor.recv::<HaltMeasurementPassed>().await?;
                                    } else {
                                        metrology
                                            .send::<HaltMeasurementFailed>(
                                                &ReviewReply::from_bytes(&result)?,
                                            )
                                            .await?;
                                        monitor.recv::<HaltMeasurementFailed>().await?;
                                    }
                                    metrology
                                        .send::<HaltMeasurementResult>(&result.as_slice())
                                        .await?;
                                    reading
                                }
                                _ => {
                                    return Err(ShellError::message(
                                        "unexpected yield investigation request",
                                    ));
                                }
                            };
                            if reading["success"] == true {
                                break reading;
                            }
                        };
                        readings.push(reading);
                    }
                    metrology.send::<Loan<MONITOR>>(monitor).await?;
                    let cleared =
                        encode(&serde_json::json!({"kind": "clearance", "readings": readings}))?;
                    metrology
                        .send::<FabricationStatus<LITHO_STATUS>>(&cleared.as_slice())
                        .await?;
                    metrology
                        .send::<FabricationStatus<DEP_STATUS>>(&cleared.as_slice())
                        .await?;
                    metrology
                        .send::<FabricationStatus<ETCH_STATUS>>(&cleared.as_slice())
                        .await?;
                };
                metrology.recv::<PublishValidation>().await?;
                let validated = validated.as_slice().try_into()?;
                metrology
                    .send::<Confirmation<ALL_VALIDATED>>(&validated)
                    .await?;
                metrology.send::<FinishValidation>(&validated).await?;
                metrology
                    .send::<FabValidation<LITHO_INBOX>>(&validated)
                    .await?;
                metrology
                    .send::<FabValidation<DEP_INBOX>>(&validated)
                    .await?;
                metrology
                    .send::<FabValidation<ETCH_INBOX>>(&validated)
                    .await?;
                metrology.send::<ValidationPublished>(&()).await?;
                metrology.send::<MonitoringClosed>(&()).await?;
                metrology.recv::<ReserveFinishingMeter>().await?;
                metrology.send::<Loan<METER>>(meter).await?;
                metrology.recv::<Loan<METER>>().await?;
            };
            async {
                let mut file_owner = rv.enter(session, &p_control_files)?;
                let file = rv.enter(session, &p_control_file)?;
                localside::file_metadata::run(&mut file_owner, file, control_files).await?;
            };
            async {
                let mut term = rv.enter(session, &p_control_term)?;
                localside::private_io::run(
                    &mut term,
                    PrivateFs::new(control_term, bus, &control_files),
                )
                .await?;
            };
            async {
                let mut controller = rv.enter(session, &p_control)?;
                let file = controller.recv::<Loan<CONTROL_FILE>>().await?;
                let [
                    mut reports,
                    mut request,
                    mut validation,
                    mut investigation,
                    mut investigated,
                    mut measurement,
                    mut measured,
                ] = [(); 7].map(|_| vec![0; 4096]);
                let mut publication = [0; 64];
                let file = ChoreoFsFile::new(control_files[0], file)
                    .read_as::<MeasurementReport<MEASUREMENT_REPORT>>(&mut reports)
                    .file(control_files[1])?
                    .write_as::<CrossReference>(&mut request)
                    .read_as::<CrossReferenceResult>(&mut validation)
                    .file(control_files[2])?
                    .write_as::<PublishValidation>(&mut publication)
                    .close_with::<ValidationPublished>()
                    .file(control_files[3])?
                    .write_as::<Investigation>(&mut investigation)
                    .read_as::<InvestigationResult>(&mut investigated)
                    .file(control_files[4])?
                    .write_as::<HaltMeasurement>(&mut measurement)
                    .read_as::<HaltMeasurementResult>(&mut measured);
                let mounts = ChoreoFsFiles::new(controller).file(file)?;
                let mut memory = vec![0; GUEST_MEMORY_BYTES];
                let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
                let guest = storage.init(&module, GuestMemory::new(&mut memory), mounts)?;
                let (exit, mounts) = guest.run_with_read_interrupt(control_read).await?;
                let status = exit.status() as i32;
                let (mut controller, (file, ())) = mounts.into_parts();
                file.into_endpoint().send::<FileExit>(&status).await?;
                controller.send::<Exit>(&status).await?;
                assert_eq!(status, 0);
            };
            async {
                let mut aligner = rv.enter(session, &p_aligner)?;
                let wafer = rv.enter(session, &p_wafer)?;
                aligner.send::<Loan<WAFER>>(wafer).await?;
                let mut files = objects.map(FileData::new);
                loop {
                    let request = aligner.offer().await?;
                    match request.label() {
                        Confirmation::<ALL_VALIDATED>::LOGICAL_LABEL => {
                            files[0].bytes = request
                                .recv::<Confirmation<ALL_VALIDATED>>()
                                .await?
                                .to_vec();
                        }
                        FileExit::LOGICAL_LABEL => {
                            let status = request.recv::<FileExit>().await?;
                            assert_eq!(status, 0);
                            break;
                        }
                        protocol::LABEL_WASI_FD_READ => {
                            let reply =
                                files[0].read(request.recv::<protocol::FdReadReqMsg>().await?)?;
                            aligner.send::<protocol::FdReadRetMsg>(&reply).await?;
                        }
                        label => {
                            drop(request);
                            localside::file_metadata::reply(
                                &mut aligner.borrow(&mut ()),
                                label,
                                &mut files,
                            )
                            .await?;
                        }
                    }
                }
            };
            async {
                let mut term = rv.enter(session, &p_terminal)?;
                localside::private_io::run(&mut term, PrivateFs::new(terminal, bus, &objects))
                    .await?;
            };
            async {
                let mut engineer = rv.enter(session, &p_engineer)?;
                let wafer = engineer.recv::<Loan<WAFER>>().await?;
                let [
                    mut stepper,
                    mut stepper_result,
                    mut deposition,
                    mut deposition_result,
                    mut etch,
                    mut etch_result,
                ] = [(); 6].map(|_| vec![0; 4096]);
                let [
                    mut mount,
                    mut mounted,
                    mut overlay,
                    mut measured,
                    mut film,
                    mut tested_film,
                    mut uniformity,
                    mut tested_etch,
                ] = [(); 8].map(|_| vec![0; 4096]);
                let mut command = [0; 64];
                let file = ChoreoFsFile::new(objects[0], wafer)
                    .file(objects[1])?
                    .write_as::<Dimension<STEPPER_CONTAMINATION>>(&mut stepper)
                    .read_as::<Reading<STEPPER_CONTAMINATION>>(&mut stepper_result)
                    .file(objects[2])?
                    .write_as::<Dimension<DEPOSITION_CONTAMINATION>>(&mut deposition)
                    .read_as::<Reading<DEPOSITION_CONTAMINATION>>(&mut deposition_result)
                    .file(objects[3])?
                    .write_as::<Dimension<ETCH_CONTAMINATION>>(&mut etch)
                    .read_as::<Reading<ETCH_CONTAMINATION>>(&mut etch_result)
                    .file(objects[4])?
                    .write_as::<Mount>(&mut mount)
                    .read_as::<Mounted>(&mut mounted)
                    .file(objects[5])?
                    .write_as::<Measure>(&mut overlay)
                    .read_as::<Measured>(&mut measured)
                    .file(objects[6])?
                    .write_as::<Film>(&mut film)
                    .read_as::<FilmResult>(&mut tested_film)
                    .file(objects[7])?
                    .write_as::<Uniformity>(&mut uniformity)
                    .read_as::<UniformityResult>(&mut tested_etch)
                    .file(objects[8])?
                    .write_as::<PublishLot>(&mut command)
                    .close_with::<LotPublished>();
                let mounts = ChoreoFsFiles::new(engineer).file(file)?;
                let mut memory = vec![0; GUEST_MEMORY_BYTES];
                let mut storage = Box::new(HibanaWasiGuestStorage::uninit());
                let guest = storage.init(&module, GuestMemory::new(&mut memory), mounts)?;
                let (exit, mounts) = guest.run_with_read_interrupt(integration_read).await?;
                let status = exit.status() as i32;
                let (mut engineer, (file, ())) = mounts.into_parts();
                let mut file = file.into_endpoint();
                file.send::<FileExit>(&status).await?;
                file.send::<ScansClosed>(&status).await?;
                engineer.send::<Exit>(&status).await?;
                assert_eq!(status, 0);
            };
            async {
                let mut stepper = rv.enter(session, &p_stepper)?;
                let mut stage = rv.enter(session, &p_stage)?;
                loop {
                    let request = stage.offer().await?;
                    match request.label() {
                        PHOTO_EXPOSURE => {
                            let exposed = simulator.apply(request.recv::<Expose>().await?).await?;
                            stage.send::<Exposed>(&encode(&exposed)?.as_slice()).await?;
                        }
                        EXPOSURE_DOSE => {
                            let mut dose = ResourceReceipt::retain(request.recv::<Dose>().await?);
                            loop {
                                stepper.send::<ReserveDoseMonitor>(&()).await?;
                                let mut monitor = stepper.recv::<Loan<MONITOR>>().await?;
                                stage.send::<Dose>(&dose.as_bytes().try_into()?).await?;
                                let result = simulator
                                    .apply_resources([dose, monitor.recv::<Dose>().await?.into()])
                                    .await?;
                                let reply = encode(&result)?;
                                if result["success"] == true {
                                    stage
                                        .send::<DosePassed>(&ReviewReply::from_bytes(&reply)?)
                                        .await?;
                                    stepper.recv::<DosePassed>().await?;
                                    stepper
                                        .send::<ReturnedAfterSuccess<MONITOR>>(monitor)
                                        .await?;
                                    stage.send::<Dosed>(&reply.as_slice()).await?;
                                    break;
                                }
                                stage
                                    .send::<DoseFailed>(&ReviewReply::from_bytes(&reply)?)
                                    .await?;
                                stepper.recv::<DoseFailed>().await?;
                                stepper.send::<ReturnedForRetry<MONITOR>>(monitor).await?;
                                stage.send::<Dosed>(&reply.as_slice()).await?;
                                dose = ResourceReceipt::retain(stage.recv::<Dose>().await?);
                            }
                        }
                        ETCH_PROFILE => {
                            let mut profile =
                                ResourceReceipt::retain(request.recv::<ReadProfile>().await?);
                            loop {
                                stepper.send::<ReserveProfileReader>(&()).await?;
                                let mut plasma = stepper.recv::<Loan<RIE>>().await?;
                                stage
                                    .send::<ReadProfile>(&profile.as_bytes().try_into()?)
                                    .await?;
                                let result = simulator
                                    .apply_resources([
                                        profile,
                                        plasma.recv::<ReadProfile>().await?.into(),
                                    ])
                                    .await?;
                                let reply = encode(&result)?;
                                if result["success"] == true {
                                    stage
                                        .send::<ProfileReadPassed>(&ReviewReply::from_bytes(
                                            &reply,
                                        )?)
                                        .await?;
                                    stepper.recv::<ProfileReadPassed>().await?;
                                    stepper.send::<ReturnedAfterSuccess<RIE>>(plasma).await?;
                                    stage.send::<ReadProfileResult>(&reply.as_slice()).await?;
                                    break;
                                }
                                stage
                                    .send::<ProfileReadFailed>(&ReviewReply::from_bytes(&reply)?)
                                    .await?;
                                stepper.recv::<ProfileReadFailed>().await?;
                                stepper.send::<ReturnedForRetry<RIE>>(plasma).await?;
                                stage.send::<ReadProfileResult>(&reply.as_slice()).await?;
                                profile =
                                    ResourceReceipt::retain(stage.recv::<ReadProfile>().await?);
                            }
                        }
                        STEPPER => {
                            request.recv::<ReserveInstrument<STEPPER>>().await?;
                            stepper.send::<Loan<STAGE>>(stage).await?;
                            stage = stepper.recv::<Loan<STAGE>>().await?;
                        }
                        CdAccepted::LOGICAL_LABEL => {
                            request.recv::<CdAccepted>().await?;
                        }
                        CdRejected::LOGICAL_LABEL => {
                            request.recv::<CdRejected>().await?;
                            let exposed = simulator.apply(stage.recv::<Expose>().await?).await?;
                            stage.send::<Exposed>(&encode(&exposed)?.as_slice()).await?;
                            {
                                let mut dose = ResourceReceipt::retain(stage.recv::<Dose>().await?);
                                loop {
                                    stepper.send::<ReserveDoseMonitor>(&()).await?;
                                    let mut monitor = stepper.recv::<Loan<MONITOR>>().await?;
                                    stage.send::<Dose>(&dose.as_bytes().try_into()?).await?;
                                    let result = simulator
                                        .apply_resources([
                                            dose,
                                            monitor.recv::<Dose>().await?.into(),
                                        ])
                                        .await?;
                                    let reply = encode(&result)?;
                                    if result["success"] == true {
                                        stage
                                            .send::<DosePassed>(&ReviewReply::from_bytes(&reply)?)
                                            .await?;
                                        stepper.recv::<DosePassed>().await?;
                                        stepper
                                            .send::<ReturnedAfterSuccess<MONITOR>>(monitor)
                                            .await?;
                                        stage.send::<Dosed>(&reply.as_slice()).await?;
                                        break;
                                    }
                                    stage
                                        .send::<CdReworkDoseFailed>(&ReviewReply::from_bytes(
                                            &reply,
                                        )?)
                                        .await?;
                                    stepper.recv::<CdReworkDoseFailed>().await?;
                                    stepper.send::<ReturnedForRetry<MONITOR>>(monitor).await?;
                                    stage.send::<Dosed>(&reply.as_slice()).await?;
                                    dose = ResourceReceipt::retain(stage.recv::<Dose>().await?);
                                }
                            }
                            let mut profile =
                                ResourceReceipt::retain(stage.recv::<ReadProfile>().await?);
                            loop {
                                stepper.send::<ReserveProfileReader>(&()).await?;
                                let mut plasma = stepper.recv::<Loan<RIE>>().await?;
                                stage
                                    .send::<ReadProfile>(&profile.as_bytes().try_into()?)
                                    .await?;
                                let result = simulator
                                    .apply_resources([
                                        profile,
                                        plasma.recv::<ReadProfile>().await?.into(),
                                    ])
                                    .await?;
                                let reply = encode(&result)?;
                                if result["success"] == true {
                                    stage
                                        .send::<ProfileReadPassed>(&ReviewReply::from_bytes(
                                            &reply,
                                        )?)
                                        .await?;
                                    stepper.recv::<ProfileReadPassed>().await?;
                                    stepper.send::<ReturnedAfterSuccess<RIE>>(plasma).await?;
                                    stage.send::<ReadProfileResult>(&reply.as_slice()).await?;
                                    break;
                                }
                                stage
                                    .send::<CdReworkProfileFailed>(&ReviewReply::from_bytes(
                                        &reply,
                                    )?)
                                    .await?;
                                stepper.recv::<CdReworkProfileFailed>().await?;
                                stepper.send::<ReturnedForRetry<RIE>>(plasma).await?;
                                stage.send::<ReadProfileResult>(&reply.as_slice()).await?;
                                profile =
                                    ResourceReceipt::retain(stage.recv::<ReadProfile>().await?);
                            }
                        }
                        ThicknessAccepted::LOGICAL_LABEL => {
                            request.recv::<ThicknessAccepted>().await?;
                        }
                        ThicknessRejected::LOGICAL_LABEL => {
                            request.recv::<ThicknessRejected>().await?;
                        }
                        CD_METROLOGY => {
                            drop(request.recv::<MeasurementClosed<CD_METROLOGY>>().await?);
                        }
                        FILM_METROLOGY => {
                            drop(request.recv::<MeasurementClosed<FILM_METROLOGY>>().await?);
                        }
                        STEPPER_CLOSED => {
                            request.recv::<LoanClosed<STEPPER_CLOSED>>().await?;
                            break;
                        }
                        _ => return Err(ShellError::message("unexpected stepper request")),
                    }
                }
            };
            async {
                let mut deposition = rv.enter(session, &p_dep)?;
                let mut chamber = rv.enter(session, &p_cvd_stage)?;
                let mut aligned = Vec::new();
                loop {
                    let request = chamber.offer().await?;
                    match request.label() {
                        Growth::LOGICAL_LABEL => {
                            let grown = simulator.apply(request.recv::<Growth>().await?).await?;
                            chamber.send::<Grown>(&encode(&grown)?.as_slice()).await?;
                        }
                        Rate::LOGICAL_LABEL => {
                            let mut rate = ResourceReceipt::retain(request.recv::<Rate>().await?);
                            loop {
                                deposition
                                    .send::<ReserveInstrument<MONITOR_STATION>>(&())
                                    .await?;
                                let mut monitor = deposition.recv::<Loan<MONITOR>>().await?;
                                chamber.send::<Rate>(&rate.as_bytes().try_into()?).await?;
                                let rated = simulator
                                    .apply_resources([rate, monitor.recv::<Rate>().await?.into()])
                                    .await?;
                                let reply = encode(&rated)?;
                                if rated["success"] == true {
                                    chamber
                                        .send::<RatePassed>(&ReviewReply::from_bytes(&reply)?)
                                        .await?;
                                    deposition.recv::<RatePassed>().await?;
                                    deposition
                                        .send::<ReturnedAfterSuccess<MONITOR>>(monitor)
                                        .await?;
                                    chamber.send::<RateResult>(&reply.as_slice()).await?;
                                    break;
                                }
                                chamber
                                    .send::<RateFailed>(&ReviewReply::from_bytes(&reply)?)
                                    .await?;
                                deposition.recv::<RateFailed>().await?;
                                deposition
                                    .send::<ReturnedForRetry<MONITOR>>(monitor)
                                    .await?;
                                chamber.send::<RateResult>(&reply.as_slice()).await?;
                                rate = ResourceReceipt::retain(chamber.recv::<Rate>().await?);
                            }
                        }
                        Alignment::LOGICAL_LABEL => {
                            let alignment =
                                ResourceReceipt::retain(request.recv::<Alignment>().await?);
                            deposition.send::<ReserveInstrument<STEPPER>>(&()).await?;
                            let mut stage = deposition.recv::<Loan<STAGE>>().await?;
                            chamber
                                .send::<Alignment>(&alignment.as_bytes().try_into()?)
                                .await?;
                            let result = simulator
                                .apply_resources([
                                    alignment,
                                    stage.recv::<Alignment>().await?.into(),
                                ])
                                .await?;
                            deposition.send::<Loan<STAGE>>(stage).await?;
                            aligned = encode(&result)?;
                            chamber.send::<Aligned>(&aligned.as_slice()).await?;
                        }
                        ReserveChamber::LOGICAL_LABEL => {
                            request.recv::<ReserveChamber>().await?;
                            deposition.send::<Loan<CVD_STAGE>>(chamber).await?;
                            chamber = deposition.recv::<Loan<CVD_STAGE>>().await?;
                        }
                        ConfirmDeposition::LOGICAL_LABEL => {
                            request.recv::<ConfirmDeposition>().await?;
                            chamber.send::<DepositionReady>(&aligned.as_slice()).await?;
                        }
                        ThicknessAccepted::LOGICAL_LABEL => {
                            request.recv::<ThicknessAccepted>().await?;
                        }
                        ThicknessRejected::LOGICAL_LABEL => {
                            request.recv::<ThicknessRejected>().await?;
                            let grown = simulator.apply(chamber.recv::<Growth>().await?).await?;
                            chamber.send::<Grown>(&encode(&grown)?.as_slice()).await?;
                            let mut rate = ResourceReceipt::retain(chamber.recv::<Rate>().await?);
                            loop {
                                deposition
                                    .send::<ReserveInstrument<MONITOR_STATION>>(&())
                                    .await?;
                                let mut monitor = deposition.recv::<Loan<MONITOR>>().await?;
                                chamber.send::<Rate>(&rate.as_bytes().try_into()?).await?;
                                let rated = simulator
                                    .apply_resources([rate, monitor.recv::<Rate>().await?.into()])
                                    .await?;
                                let reply = encode(&rated)?;
                                if rated["success"] == true {
                                    chamber
                                        .send::<RatePassed>(&ReviewReply::from_bytes(&reply)?)
                                        .await?;
                                    deposition.recv::<RatePassed>().await?;
                                    deposition
                                        .send::<ReturnedAfterSuccess<MONITOR>>(monitor)
                                        .await?;
                                    chamber.send::<RateResult>(&reply.as_slice()).await?;
                                    break;
                                }
                                chamber
                                    .send::<ThicknessReworkRateFailed>(&ReviewReply::from_bytes(
                                        &reply,
                                    )?)
                                    .await?;
                                deposition.recv::<ThicknessReworkRateFailed>().await?;
                                deposition
                                    .send::<ReturnedForRetry<MONITOR>>(monitor)
                                    .await?;
                                chamber.send::<RateResult>(&reply.as_slice()).await?;
                                rate = ResourceReceipt::retain(chamber.recv::<Rate>().await?);
                            }
                        }
                        ProfileAccepted::LOGICAL_LABEL => {
                            request.recv::<ProfileAccepted>().await?;
                        }
                        ProfileRejected::LOGICAL_LABEL => {
                            request.recv::<ProfileRejected>().await?;
                        }
                        DEP => {
                            request.recv::<ReserveInstrument<DEP>>().await?;
                            deposition.send::<Loan<CVD_STAGE>>(chamber).await?;
                            chamber = deposition.recv::<Loan<CVD_STAGE>>().await?;
                        }
                        DEP_CLOSED => {
                            request.recv::<LoanClosed<DEP_CLOSED>>().await?;
                            break;
                        }
                        _ => {
                            return Err(ShellError::message(
                                "unexpected deposition chamber request",
                            ));
                        }
                    }
                }
            };
            async {
                let mut etcher = rv.enter(session, &p_etch_operator)?;
                let mut plasma = rv.enter(session, &p_rie)?;
                let mut power = rv.enter(session, &p_etch_power)?;
                let mut stressed = Vec::new();
                let mut inspected = Vec::new();
                loop {
                    let request = plasma.offer().await?;
                    match request.label() {
                        REACTIVE_ION_ETCH => {
                            let etch =
                                ResourceReceipt::retain(request.recv::<ReactiveEtch>().await?);
                            plasma
                                .send::<ReactiveEtch>(&etch.as_bytes().try_into()?)
                                .await?;
                            let etched = simulator
                                .apply_resources([etch, power.recv::<ReactiveEtch>().await?.into()])
                                .await?;
                            let result = encode(&etched)?;
                            if etched["success"] == true {
                                plasma
                                    .send::<EtchLoaded>(&ReviewReply::from_bytes(&result)?)
                                    .await?;
                                power.recv::<EtchLoaded>().await?;
                            } else {
                                plasma
                                    .send::<EtchFailed>(&ReviewReply::from_bytes(&result)?)
                                    .await?;
                                power.recv::<EtchFailed>().await?;
                            }
                            plasma.send::<EtchResult>(&result.as_slice()).await?;
                        }
                        ETCH_RATE => {
                            let mut rate =
                                ResourceReceipt::retain(request.recv::<EtchRate>().await?);
                            loop {
                                etcher.send::<ReserveEtchMonitor>(&()).await?;
                                let mut monitor = etcher.recv::<Loan<MONITOR>>().await?;
                                plasma
                                    .send::<EtchRate>(&rate.as_bytes().try_into()?)
                                    .await?;
                                let rated = simulator
                                    .apply_resources([
                                        rate,
                                        monitor.recv::<EtchRate>().await?.into(),
                                    ])
                                    .await?;
                                let reply = encode(&rated)?;
                                if rated["success"] == true {
                                    plasma
                                        .send::<EtchRatePassed>(&ReviewReply::from_bytes(&reply)?)
                                        .await?;
                                    etcher.recv::<EtchRatePassed>().await?;
                                    etcher
                                        .send::<ReturnedAfterSuccess<MONITOR>>(monitor)
                                        .await?;
                                    plasma.send::<EtchRated>(&reply.as_slice()).await?;
                                    break;
                                }
                                plasma
                                    .send::<EtchRateFailed>(&ReviewReply::from_bytes(&reply)?)
                                    .await?;
                                etcher.recv::<EtchRateFailed>().await?;
                                etcher.send::<ReturnedForRetry<MONITOR>>(monitor).await?;
                                plasma.send::<EtchRated>(&reply.as_slice()).await?;
                                rate = ResourceReceipt::retain(plasma.recv::<EtchRate>().await?);
                            }
                        }
                        FILM_STRESS => {
                            let stress = ResourceReceipt::retain(request.recv::<Stress>().await?);
                            etcher.send::<ReserveChamber>(&()).await?;
                            let mut chamber = etcher.recv::<Loan<CVD_STAGE>>().await?;
                            plasma
                                .send::<Stress>(&stress.as_bytes().try_into()?)
                                .await?;
                            let result = simulator
                                .apply_resources([stress, chamber.recv::<Stress>().await?.into()])
                                .await?;
                            etcher.send::<Loan<CVD_STAGE>>(chamber).await?;
                            stressed = encode(&result)?;
                            plasma.send::<StressReading>(&stressed.as_slice()).await?;
                        }
                        ReserveProfileReader::LOGICAL_LABEL => {
                            request.recv::<ReserveProfileReader>().await?;
                            etcher.send::<Loan<RIE>>(plasma).await?;
                            let returned = etcher.offer().await?;
                            plasma = match returned.label() {
                                ReturnedAfterSuccess::<RIE>::LOGICAL_LABEL => {
                                    returned.recv::<ReturnedAfterSuccess<RIE>>().await?
                                }
                                _ => returned.recv::<ReturnedForRetry<RIE>>().await?,
                            };
                        }
                        PATTERN_ETCH => {
                            let pattern =
                                ResourceReceipt::retain(request.recv::<PatternEtch>().await?);
                            plasma
                                .send::<PatternEtch>(&pattern.as_bytes().try_into()?)
                                .await?;
                            let patterned = simulator
                                .apply_resources([
                                    pattern,
                                    power.recv::<PatternEtch>().await?.into(),
                                ])
                                .await?;
                            plasma
                                .send::<PatternResult>(&encode(&patterned)?.as_slice())
                                .await?;
                        }
                        ETCH_ENDPOINT => {
                            let inspection =
                                ResourceReceipt::retain(request.recv::<InspectPattern>().await?);
                            etcher.send::<ReserveEtchMonitor>(&()).await?;
                            let mut monitor = etcher.recv::<Loan<MONITOR>>().await?;
                            plasma
                                .send::<InspectPattern>(&inspection.as_bytes().try_into()?)
                                .await?;
                            let result = simulator
                                .apply_resources([
                                    inspection,
                                    monitor.recv::<InspectPattern>().await?.into(),
                                ])
                                .await?;
                            etcher.send::<Loan<MONITOR>>(monitor).await?;
                            inspected = encode(&result)?;
                            plasma
                                .send::<PatternInspection>(&inspected.as_slice())
                                .await?;
                        }
                        ConfirmEtch::LOGICAL_LABEL => {
                            request.recv::<ConfirmEtch>().await?;
                            plasma.send::<EtchReady>(&stressed.as_slice()).await?;
                        }
                        ConfirmLithography::LOGICAL_LABEL => {
                            request.recv::<ConfirmLithography>().await?;
                            plasma
                                .send::<LithographyReady>(&inspected.as_slice())
                                .await?;
                        }
                        ETCH_OPERATOR => {
                            request.recv::<ReserveInstrument<ETCH_OPERATOR>>().await?;
                            etcher.send::<Loan<RIE>>(plasma).await?;
                            plasma = etcher.recv::<Loan<RIE>>().await.map_err(|error| {
                                ShellError::message(format!(
                                    "etch operator receiving the scanner’s chamber return: {error:?}"
                                ))
                            })?;
                        }
                        CdAccepted::LOGICAL_LABEL => {
                            request.recv::<CdAccepted>().await?;
                            power.recv::<CdAccepted>().await?;
                        }
                        CdRejected::LOGICAL_LABEL => {
                            request.recv::<CdRejected>().await?;
                            power.recv::<CdRejected>().await?;
                        }
                        ProfileAccepted::LOGICAL_LABEL => {
                            request.recv::<ProfileAccepted>().await?;
                            power.recv::<ProfileAccepted>().await?;
                        }
                        ProfileRejected::LOGICAL_LABEL => {
                            request.recv::<ProfileRejected>().await?;
                            power.recv::<ProfileRejected>().await?;
                            loop {
                                let etch =
                                    ResourceReceipt::retain(plasma.recv::<ReactiveEtch>().await?);
                                plasma
                                    .send::<ReactiveEtch>(&etch.as_bytes().try_into()?)
                                    .await?;
                                let etched = simulator
                                    .apply_resources([
                                        etch,
                                        power.recv::<ReactiveEtch>().await?.into(),
                                    ])
                                    .await?;
                                let result = encode(&etched)?;
                                if etched["success"] == true {
                                    plasma
                                        .send::<EtchLoaded>(&ReviewReply::from_bytes(&result)?)
                                        .await?;
                                    power.recv::<EtchLoaded>().await?;
                                    plasma.send::<EtchResult>(&result.as_slice()).await?;
                                    break;
                                }
                                plasma
                                    .send::<ProfileReworkEtchFailed>(&ReviewReply::from_bytes(
                                        &result,
                                    )?)
                                    .await?;
                                power.recv::<ProfileReworkEtchFailed>().await?;
                                plasma.send::<EtchResult>(&result.as_slice()).await?;
                            }
                            let mut rate =
                                ResourceReceipt::retain(plasma.recv::<EtchRate>().await?);
                            loop {
                                etcher.send::<ReserveEtchMonitor>(&()).await?;
                                let mut monitor = etcher.recv::<Loan<MONITOR>>().await?;
                                plasma
                                    .send::<EtchRate>(&rate.as_bytes().try_into()?)
                                    .await?;
                                let rated = simulator
                                    .apply_resources([
                                        rate,
                                        monitor.recv::<EtchRate>().await?.into(),
                                    ])
                                    .await?;
                                let reply = encode(&rated)?;
                                if rated["success"] == true {
                                    plasma
                                        .send::<EtchRatePassed>(&ReviewReply::from_bytes(&reply)?)
                                        .await?;
                                    etcher.recv::<EtchRatePassed>().await?;
                                    etcher
                                        .send::<ReturnedAfterSuccess<MONITOR>>(monitor)
                                        .await?;
                                    plasma.send::<EtchRated>(&reply.as_slice()).await?;
                                    break;
                                }
                                plasma
                                    .send::<ProfileReworkRateFailed>(&ReviewReply::from_bytes(
                                        &reply,
                                    )?)
                                    .await?;
                                etcher.recv::<ProfileReworkRateFailed>().await?;
                                etcher.send::<ReturnedForRetry<MONITOR>>(monitor).await?;
                                plasma.send::<EtchRated>(&reply.as_slice()).await?;
                                rate = ResourceReceipt::retain(plasma.recv::<EtchRate>().await?);
                            }
                        }
                        ETCH_METROLOGY => {
                            drop(request.recv::<MeasurementClosed<ETCH_METROLOGY>>().await?);
                        }
                        ETCH_CLOSED => {
                            request.recv::<LoanClosed<ETCH_CLOSED>>().await?;
                            break;
                        }
                        _ => return Err(ShellError::message("unexpected etch chamber request")),
                    }
                }
            };
            async {
                let mut scanner = rv.enter(session, &scanner_program)?;
                let validated = scanner.recv::<FinishValidation>().await?.to_vec();
                let mount = loop {
                    let request = scanner.offer().await?;
                    let label = request.label();
                    let mut accepted = match label {
                        STEPPER_CONTAMINATION => request
                            .recv::<Dimension<STEPPER_CONTAMINATION>>()
                            .await?
                            .as_bytes()
                            .to_vec(),
                        DEPOSITION_CONTAMINATION => request
                            .recv::<Dimension<DEPOSITION_CONTAMINATION>>()
                            .await?
                            .as_bytes()
                            .to_vec(),
                        ETCH_CONTAMINATION => request
                            .recv::<Dimension<ETCH_CONTAMINATION>>()
                            .await?
                            .as_bytes()
                            .to_vec(),
                        Mount::LOGICAL_LABEL => {
                            break ResourceReceipt::retain(request.recv::<Mount>().await?);
                        }
                        _ => return Err(ShellError::message("unexpected contamination request")),
                    };
                    scanner.send::<ReserveInstrument<STEPPER>>(&()).await?;
                    scanner.send::<ReserveInstrument<DEP>>(&()).await?;
                    scanner
                        .send::<ReserveInstrument<ETCH_OPERATOR>>(&())
                        .await?;
                    let mut stage = scanner.recv::<Loan<STAGE>>().await?;
                    let mut chamber = scanner.recv::<Loan<CVD_STAGE>>().await?;
                    let mut plasma = scanner.recv::<Loan<RIE>>().await?;
                    let reply = loop {
                        let result = match label {
                            STEPPER_CONTAMINATION => {
                                let arguments =
                                    InstrumentRequest::<STEPPER_CONTAMINATION>::try_from(
                                        accepted.as_slice(),
                                    )?;
                                scanner
                                    .send::<ScanStep<STEPPER_CONTAMINATION, STAGE>>(&arguments)
                                    .await?;
                                scanner
                                    .send::<ScanStep<STEPPER_CONTAMINATION, CVD_STAGE>>(&arguments)
                                    .await?;
                                scanner
                                    .send::<ScanStep<STEPPER_CONTAMINATION, RIE>>(&arguments)
                                    .await?;
                                simulator
                                    .apply_resources([
                                        stage
                                            .recv::<ScanStep<STEPPER_CONTAMINATION, STAGE>>()
                                            .await?
                                            .into(),
                                        chamber
                                            .recv::<ScanStep<STEPPER_CONTAMINATION, CVD_STAGE>>()
                                            .await?
                                            .into(),
                                        plasma
                                            .recv::<ScanStep<STEPPER_CONTAMINATION, RIE>>()
                                            .await?
                                            .into(),
                                    ])
                                    .await?
                            }
                            DEPOSITION_CONTAMINATION => {
                                let arguments =
                                    InstrumentRequest::<DEPOSITION_CONTAMINATION>::try_from(
                                        accepted.as_slice(),
                                    )?;
                                scanner
                                    .send::<ScanStep<DEPOSITION_CONTAMINATION, STAGE>>(&arguments)
                                    .await?;
                                scanner
                                    .send::<ScanStep<DEPOSITION_CONTAMINATION, CVD_STAGE>>(
                                        &arguments,
                                    )
                                    .await?;
                                scanner
                                    .send::<ScanStep<DEPOSITION_CONTAMINATION, RIE>>(&arguments)
                                    .await?;
                                simulator
                                    .apply_resources([
                                        stage
                                            .recv::<ScanStep<DEPOSITION_CONTAMINATION, STAGE>>()
                                            .await?
                                            .into(),
                                        chamber
                                            .recv::<ScanStep<DEPOSITION_CONTAMINATION, CVD_STAGE>>()
                                            .await?
                                            .into(),
                                        plasma
                                            .recv::<ScanStep<DEPOSITION_CONTAMINATION, RIE>>()
                                            .await?
                                            .into(),
                                    ])
                                    .await?
                            }
                            ETCH_CONTAMINATION => {
                                let arguments = InstrumentRequest::<ETCH_CONTAMINATION>::try_from(
                                    accepted.as_slice(),
                                )?;
                                scanner
                                    .send::<ScanStep<ETCH_CONTAMINATION, STAGE>>(&arguments)
                                    .await?;
                                scanner
                                    .send::<ScanStep<ETCH_CONTAMINATION, CVD_STAGE>>(&arguments)
                                    .await?;
                                scanner
                                    .send::<ScanStep<ETCH_CONTAMINATION, RIE>>(&arguments)
                                    .await?;
                                simulator
                                    .apply_resources([
                                        stage
                                            .recv::<ScanStep<ETCH_CONTAMINATION, STAGE>>()
                                            .await?
                                            .into(),
                                        chamber
                                            .recv::<ScanStep<ETCH_CONTAMINATION, CVD_STAGE>>()
                                            .await?
                                            .into(),
                                        plasma
                                            .recv::<ScanStep<ETCH_CONTAMINATION, RIE>>()
                                            .await?
                                            .into(),
                                    ])
                                    .await?
                            }
                            _ => unreachable!("request was received for this label"),
                        };
                        let reply = encode(&result)?;
                        if label != ETCH_CONTAMINATION {
                            break reply;
                        }
                        if result["success"] == true {
                            scanner
                                .send::<EtchScanPassed>(&ReviewReply::from_bytes(&reply)?)
                                .await?;
                            plasma.recv::<EtchScanPassed>().await?;
                            scanner
                                .send::<Reading<ETCH_CONTAMINATION>>(&reply.as_slice())
                                .await?;
                            break reply;
                        }
                        scanner
                            .send::<EtchScanFailed>(&ReviewReply::from_bytes(&reply)?)
                            .await?;
                        plasma.recv::<EtchScanFailed>().await?;
                        scanner
                            .send::<Reading<ETCH_CONTAMINATION>>(&reply.as_slice())
                            .await?;
                        accepted = scanner
                            .recv::<Dimension<ETCH_CONTAMINATION>>()
                            .await?
                            .as_bytes()
                            .to_vec();
                    };
                    scanner.send::<Loan<STAGE>>(stage).await?;
                    scanner.send::<Loan<CVD_STAGE>>(chamber).await?;
                    scanner.send::<Loan<RIE>>(plasma).await?;
                    match label {
                        STEPPER_CONTAMINATION => {
                            scanner
                                .send::<Reading<STEPPER_CONTAMINATION>>(&reply.as_slice())
                                .await?
                        }
                        DEPOSITION_CONTAMINATION => {
                            scanner
                                .send::<Reading<DEPOSITION_CONTAMINATION>>(&reply.as_slice())
                                .await?
                        }
                        ETCH_CONTAMINATION => {}
                        _ => unreachable!("request was received for this label"),
                    }
                };
                scanner.send::<ReserveInstrument<STEPPER>>(&()).await?;
                scanner.send::<ReserveFinishingMeter>(&()).await?;
                let mut stage = scanner.recv::<Loan<STAGE>>().await?;
                let mut meter = scanner.recv::<Loan<METER>>().await?;
                scanner.send::<Mount>(&mount.as_bytes().try_into()?).await?;
                let mounted = simulator.apply(stage.recv::<Mount>().await?).await?;
                scanner
                    .send::<Mounted>(&encode(&mounted)?.as_slice())
                    .await?;

                let overlay = loop {
                    let arguments = scanner.recv::<Measure>().await?.as_bytes().try_into()?;
                    scanner.send::<OverlayStage>(&arguments).await?;
                    scanner.send::<OverlayMeter>(&arguments).await?;
                    let overlay = simulator
                        .apply_resources([
                            stage.recv::<OverlayStage>().await?.into(),
                            meter.recv::<OverlayMeter>().await?.into(),
                        ])
                        .await?;
                    let reply = encode(&overlay)?;
                    if overlay["success"] == true {
                        scanner
                            .send::<OverlayPassed>(&ReviewReply::from_bytes(&reply)?)
                            .await?;
                        meter.recv::<OverlayPassed>().await?;
                    } else {
                        scanner
                            .send::<OverlayFailed>(&ReviewReply::from_bytes(&reply)?)
                            .await?;
                        meter.recv::<OverlayFailed>().await?;
                    }
                    scanner.send::<Measured>(&reply.as_slice()).await?;
                    if overlay["success"] == true {
                        break overlay;
                    }
                };

                let mut calibration = Vec::with_capacity(3);
                for _ in [(); 2] {
                    let request = scanner.offer().await?;
                    match request.label() {
                        FINAL_CD => {
                            let mut arguments = request
                                .recv::<Dimension<FINAL_CD>>()
                                .await?
                                .as_bytes()
                                .try_into()?;
                            let cd = loop {
                                scanner.send::<CdStage>(&arguments).await?;
                                scanner.send::<CdMeter>(&arguments).await?;
                                let cd = simulator
                                    .apply_resources([
                                        stage.recv::<CdStage>().await?.into(),
                                        meter.recv::<CdMeter>().await?.into(),
                                    ])
                                    .await?;
                                let reply = encode(&cd)?;
                                if cd["success"] == true {
                                    scanner
                                        .send::<FinalCdPassed>(&ReviewReply::from_bytes(&reply)?)
                                        .await?;
                                    meter.recv::<FinalCdPassed>().await?;
                                } else {
                                    scanner
                                        .send::<FinalCdFailed>(&ReviewReply::from_bytes(&reply)?)
                                        .await?;
                                    meter.recv::<FinalCdFailed>().await?;
                                }
                                scanner.send::<Reading<FINAL_CD>>(&reply.as_slice()).await?;
                                if cd["success"] == true {
                                    break cd;
                                }
                                arguments = scanner
                                    .recv::<Dimension<FINAL_CD>>()
                                    .await?
                                    .as_bytes()
                                    .try_into()?;
                            };
                            calibration.push(cd);
                        }
                        THICKNESS_VERIFICATION => {
                            let mut arguments = request
                                .recv::<Dimension<THICKNESS_VERIFICATION>>()
                                .await?
                                .as_bytes()
                                .try_into()?;
                            let thickness = loop {
                                scanner
                                    .send::<Dimension<THICKNESS_VERIFICATION>>(&arguments)
                                    .await?;
                                let thickness = simulator
                                    .apply(meter.recv::<Dimension<THICKNESS_VERIFICATION>>().await?)
                                    .await?;
                                let reply = encode(&thickness)?;
                                if thickness["success"] == true {
                                    scanner
                                        .send::<ThicknessVerificationPassed>(
                                            &ReviewReply::from_bytes(&reply)?,
                                        )
                                        .await?;
                                    meter.recv::<ThicknessVerificationPassed>().await?;
                                } else {
                                    scanner
                                        .send::<ThicknessVerificationFailed>(
                                            &ReviewReply::from_bytes(&reply)?,
                                        )
                                        .await?;
                                    meter.recv::<ThicknessVerificationFailed>().await?;
                                }
                                scanner
                                    .send::<Reading<THICKNESS_VERIFICATION>>(&reply.as_slice())
                                    .await?;
                                if thickness["success"] == true {
                                    break thickness;
                                }
                                arguments = scanner
                                    .recv::<Dimension<THICKNESS_VERIFICATION>>()
                                    .await?
                                    .as_bytes()
                                    .try_into()?;
                            };
                            let arguments = scanner
                                .recv::<Dimension<REFERENCE_DATUM>>()
                                .await?
                                .as_bytes()
                                .try_into()?;
                            scanner.send::<DatumStage>(&arguments).await?;
                            scanner.send::<DatumMeter>(&arguments).await?;
                            let datum = simulator
                                .apply_resources([
                                    stage.recv::<DatumStage>().await?.into(),
                                    meter.recv::<DatumMeter>().await?.into(),
                                ])
                                .await?;
                            scanner
                                .send::<Reading<REFERENCE_DATUM>>(&encode(&datum)?.as_slice())
                                .await?;
                            calibration.extend([thickness, datum]);
                        }
                        _ => return Err(ShellError::message("unexpected finishing measurement")),
                    }
                }
                scanner.send::<Loan<STAGE>>(stage).await?;
                scanner.send::<Loan<METER>>(meter).await?;

                let mut material_checks = Vec::with_capacity(2);
                for _ in [(); 2] {
                    let request = scanner.offer().await?;
                    match request.label() {
                        Film::LOGICAL_LABEL => {
                            let arguments = request.recv::<Film>().await?.as_bytes().try_into()?;
                            scanner.send::<ReserveInstrument<DEP>>(&()).await?;
                            let mut chamber = scanner.recv::<Loan<CVD_STAGE>>().await?;
                            scanner.send::<Film>(&arguments).await?;
                            let film = simulator.apply(chamber.recv::<Film>().await?).await?;
                            scanner.send::<Loan<CVD_STAGE>>(chamber).await?;
                            scanner
                                .send::<FilmResult>(&encode(&film)?.as_slice())
                                .await?;
                            material_checks.push(film);
                        }
                        Uniformity::LOGICAL_LABEL => {
                            let mut arguments =
                                request.recv::<Uniformity>().await?.as_bytes().try_into()?;
                            scanner
                                .send::<ReserveInstrument<ETCH_OPERATOR>>(&())
                                .await?;
                            let mut plasma = scanner.recv::<Loan<RIE>>().await?;
                            let etch = loop {
                                scanner.send::<Uniformity>(&arguments).await?;
                                let etch =
                                    simulator.apply(plasma.recv::<Uniformity>().await?).await?;
                                let reply = encode(&etch)?;
                                if etch["success"] == true {
                                    scanner
                                        .send::<UniformityPassed>(&ReviewReply::from_bytes(&reply)?)
                                        .await?;
                                    plasma.recv::<UniformityPassed>().await?;
                                    scanner.send::<UniformityResult>(&reply.as_slice()).await?;
                                    break etch;
                                }
                                scanner
                                    .send::<UniformityFailed>(&ReviewReply::from_bytes(&reply)?)
                                    .await?;
                                plasma.recv::<UniformityFailed>().await?;
                                scanner.send::<UniformityResult>(&reply.as_slice()).await?;
                                arguments =
                                    scanner.recv::<Uniformity>().await?.as_bytes().try_into()?;
                            };
                            scanner.send::<Loan<RIE>>(plasma).await?;
                            material_checks.push(etch);
                        }
                        _ => return Err(ShellError::message("unexpected material check")),
                    }
                }
                scanner.recv::<PublishLot>().await.map_err(|error| {
                    ShellError::message(format!(
                        "scanner receiving the lot publication request: {error:?}"
                    ))
                })?;
                let result = serde_json::json!({
                    "validation": super::decode(&validated)?,
                    "overlay": overlay,
                    "calibration": calibration,
                    "material_checks": material_checks,
                });
                if result["overlay"]["success"] != true
                    || calibration
                        .iter()
                        .chain(&material_checks)
                        .any(|result| result["success"] != true)
                {
                    return Err(ShellError::message(
                        "cannot publish a lot with unsuccessful checks",
                    ));
                }
                let disposition = encode(&result)?;
                scanner
                    .send::<LotDisposition<LITHO_INBOX>>(&disposition.as_slice())
                    .await?;
                scanner
                    .send::<LotDisposition<DEP_INBOX>>(&disposition.as_slice())
                    .await?;
                scanner
                    .send::<LotDisposition<ETCH_INBOX>>(&disposition.as_slice())
                    .await?;
                scanner.send::<LotPublished>(&()).await?;
                let status = scanner.recv::<ScansClosed>().await?;
                scanner.send::<LoanClosed<STEPPER_CLOSED>>(&status).await?;
                scanner.send::<LoanClosed<DEP_CLOSED>>(&status).await?;
                scanner.send::<LoanClosed<ETCH_CLOSED>>(&status).await?;
            };
            Ok::<(), ShellError>(())
        },
        io.run(bus),
    )
    .await;
    bus.checkpoint(session.raw(), producer.checkpoint());
    io.finish(bus, result, Some("15H fabrication and lot disposition"))
        .await
}
