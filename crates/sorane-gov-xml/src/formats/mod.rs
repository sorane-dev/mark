// SPDX-License-Identifier: MIT OR Apache-2.0

//! Schema detection and structured inspection for Japanese official XML formats.

pub mod cals;
pub mod deduction_cert;
pub mod egov;
pub mod etax;
pub mod generic;
pub mod jma;
pub mod jp_pint;
pub mod jpo;
pub mod moj_touki;
pub mod myna;
pub mod xml_view;

use crate::{
    error::GovXmlError,
    ir::{DocKind, GovDocument},
    xml_util::DEFAULT_MAX_XML_BYTES,
};

/// Detect the official document kind from raw XML or ZIP bytes without full parsing.
pub fn detect_kind(bytes: &[u8]) -> Option<DocKind> {
    if bytes.is_empty() {
        return None;
    }
    #[cfg(feature = "zip")]
    if crate::zip::is_zip_bytes(bytes) {
        if egov::is_egov_zip(bytes) {
            return Some(DocKind::EgovPackage);
        }
        return None;
    }
    if bytes.len() > DEFAULT_MAX_XML_BYTES {
        return None;
    }
    if etax::is_eltax_xml(bytes) {
        return Some(DocKind::Eltax);
    }
    if deduction_cert::is_deduction_cert_xml(bytes) {
        return Some(DocKind::TaxDeductionCert);
    }
    if etax::is_etax_xml(bytes) {
        return Some(DocKind::Etax);
    }
    if jp_pint::is_jp_pint_xml(bytes) {
        return Some(DocKind::JpPintInvoice);
    }
    if myna::is_health_check_xml(bytes) {
        return Some(DocKind::MynaHealthCheck);
    }
    if myna::is_medical_expense_xml(bytes) {
        return Some(DocKind::MynaMedicalExpense);
    }
    if jma::is_jma_xml(bytes) {
        return Some(DocKind::JmaDisaster);
    }
    if jma::is_l_alert_xml(bytes) {
        return Some(DocKind::LAlertCommons);
    }
    if jpo::is_jpo_xml(bytes) {
        return Some(DocKind::JpoPatent);
    }
    if cals::is_cals_xml(bytes) {
        return Some(DocKind::CalsEc);
    }
    if moj_touki::is_moj_touki_xml(bytes) {
        return Some(DocKind::MojTouki);
    }
    if egov::is_egov_xml(bytes) {
        return Some(DocKind::EgovOfficial);
    }
    if crate::xml_util::looks_like_xml(bytes) {
        return Some(DocKind::GenericXml);
    }
    None
}

/// Inspect raw XML or ZIP bytes and produce a unified [`GovDocument`].
pub fn inspect(bytes: &[u8]) -> Result<GovDocument, GovXmlError> {
    if bytes.is_empty() {
        return Err(GovXmlError::XmlParse("empty input".into()));
    }
    #[cfg(feature = "zip")]
    if crate::zip::is_zip_bytes(bytes) {
        return egov::inspect_zip(bytes);
    }
    #[cfg(not(feature = "zip"))]
    if bytes.starts_with(b"PK\x03\x04") {
        return Err(GovXmlError::Unsupported(
            "ZIP support is disabled (enable the 'zip' feature)".into(),
        ));
    }

    if bytes.len() > DEFAULT_MAX_XML_BYTES {
        return Err(GovXmlError::SizeLimit(format!(
            "XML exceeds {DEFAULT_MAX_XML_BYTES} bytes"
        )));
    }

    match detect_kind(bytes) {
        Some(DocKind::TaxDeductionCert) => deduction_cert::inspect(bytes),
        Some(DocKind::Etax | DocKind::Eltax) => etax::inspect(bytes),
        Some(DocKind::JpPintInvoice) => jp_pint::inspect(bytes),
        Some(DocKind::MynaHealthCheck | DocKind::MynaMedicalExpense) => myna::inspect(bytes),
        Some(DocKind::JmaDisaster | DocKind::LAlertCommons) => jma::inspect(bytes),
        Some(DocKind::JpoPatent) => jpo::inspect(bytes),
        Some(DocKind::CalsEc) => cals::inspect(bytes),
        Some(DocKind::MojTouki) => moj_touki::inspect(bytes),
        Some(DocKind::EgovOfficial) => egov::inspect_xml(bytes),
        Some(DocKind::GenericXml) => generic::inspect(bytes),
        Some(DocKind::EgovPackage | DocKind::CustomXmlView) | None => Err(GovXmlError::XmlParse(
            "input is not recognized as XML or ZIP".into(),
        )),
    }
}
