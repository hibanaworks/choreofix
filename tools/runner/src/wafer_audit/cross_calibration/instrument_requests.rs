//! Validate each declared instrument request, including requests refused before
//! a simulator call. The fixed schema kind is part of the application wire ABI.
use crate::{evidence::Result, journal::Journal, projection::ProjectedPayload::Wire};

pub(super) fn check(journal: &Journal) -> Result<usize> {
    let mut checked = 0;
    for (id, frame) in journal.application_data() {
        let Wire(schema) = frame.payload else {
            continue;
        };
        if schema & 0xffff_ff00 != 0xac15_0000 {
            continue;
        }
        let (field, expected) = match schema as u8 {
            3 | 20 => ("process", "film_integrity_check"),
            4 => ("process", "etch_uniformity_check"),
            6 => ("process", "overlay_alignment"),
            7 => ("measurement", "overlay_alignment"),
            21 => ("check_type", "cross_reference"),
            32 => ("process", "cvd_growth"),
            50 | 163 => ("measurement", "cd_measurement"),
            51 => ("measurement", "thickness_measurement"),
            52 => ("measurement", "profile_measurement"),
            62 => ("check_type", "deposition_rate"),
            66 => ("process", "photo_exposure"),
            68 => ("process", "reactive_ion_etch"),
            72 => ("measurement", "alignment_check"),
            73 => ("measurement", "thickness_verification"),
            75 => ("check_type", "exposure_dose"),
            76 => ("check_type", "etch_rate"),
            82 => ("process", "pattern_transfer_etch"),
            83 => ("check_type", "etch_endpoint"),
            92 => ("process", "read_etch_profile_sensors"),
            101 => ("process", "read_alignment_sensors"),
            121 => ("process", "read_film_stress_sensors"),
            166 => ("process", "read_reference_datum"),
            172..=174 => ("process", "contamination_scan"),
            207 => ("check_type", "yield_investigation"),
            208 => ("measurement", "yield_halt_measurement"),
            _ => return Err(format!("unknown instrument request schema {schema:#x}").into()),
        };
        let value = frame.value()?;
        if value.as_object().is_none_or(|fields| fields.len() != 1)
            || value[field].as_str().is_none_or(|operation| {
                operation
                    .to_lowercase()
                    .replace(['-', ' '], "_")
                    .trim_matches('_')
                    != expected
            })
        {
            return Err(
                format!("instrument request frame {id} differs from its declared schema").into(),
            );
        }
        checked += 1;
    }
    Ok(checked)
}
