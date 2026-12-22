// SPDX-License-Identifier: MIT OR Apache-2.0

//! Trait-based format handler registry uniting built-in readers, custom Rust handlers,
//! and declarative [`XmlViewDefinition`] JSON views under a single priority pipeline.

use std::sync::LazyLock;

use crate::{
    error::GovXmlError,
    formats::{self, xml_view::XmlViewDefinition},
    ir::{DocKind, GovDocument},
    xml_util::{DEFAULT_MAX_XML_BYTES, ParsedXml, PreparedXml},
};

/// Unified interface implemented by built-in XML readers, custom Rust handlers,
/// and declarative JSON view definitions ([`XmlViewDefinition`]).
pub trait XmlFormatHandler: Send + Sync {
    /// Stable ASCII identifier (e.g. `"tax-deduction-cert"`, `"moj-touki"`).
    fn id(&self) -> &str;

    /// Human-readable display label.
    fn label(&self) -> &str;

    /// Broad [`DocKind`] classification returned when this handler matches.
    fn doc_kind(&self) -> DocKind;

    /// Dispatch priority (lower numbers run first).
    fn priority(&self) -> u16 {
        50
    }

    /// Markdown code-fence language tags associated with this handler.
    fn fence_languages(&self) -> &[&str] {
        &[]
    }

    /// Return true if this handler claims the given (lowercase) Markdown code-fence language.
    fn matches_fence_language(&self, lang: &str) -> bool {
        self.fence_languages()
            .iter()
            .any(|f| f.eq_ignore_ascii_case(lang))
    }

    /// Return true if matching requires a parsed DOM (`matches_parsed`) rather than byte sniffing.
    fn uses_dom_matcher(&self) -> bool {
        false
    }

    /// Fast byte-prefix match used when `uses_dom_matcher()` is false.
    fn matches_bytes(&self, _bytes: &[u8]) -> bool {
        false
    }

    /// Match against a single-pass parsed XML document.
    fn matches_parsed(&self, parsed: &ParsedXml<'_>) -> bool {
        self.matches_bytes(parsed.bytes)
    }

    /// Inspect a matched [`ParsedXml`] document into a [`GovDocument`].
    fn inspect_parsed(&self, parsed: &ParsedXml<'_>) -> Result<GovDocument, GovXmlError>;
}

struct RegisteredHandler {
    order: usize,
    handler: Box<dyn XmlFormatHandler>,
}

/// Priority-ordered registry of [`XmlFormatHandler`] implementations.
pub struct FormatRegistry {
    handlers: Vec<RegisteredHandler>,
    next_order: usize,
    has_dom_matchers: bool,
}

impl Default for FormatRegistry {
    fn default() -> Self {
        Self::builtin()
    }
}

static BUILTIN_REGISTRY: LazyLock<FormatRegistry> = LazyLock::new(FormatRegistry::builtin);

impl FormatRegistry {
    /// Create an empty registry with no handlers.
    pub fn empty() -> Self {
        Self {
            handlers: Vec::new(),
            next_order: 0,
            has_dom_matchers: false,
        }
    }

    /// Build a registry pre-populated with all built-in Japanese official XML handlers
    /// in their canonical precedence order.
    pub fn builtin() -> Self {
        let mut reg = Self::empty();
        reg.register(BuiltinHandler {
            id: "eltax",
            label: "eLTAX 地方税電子申告 XML",
            kind: DocKind::Eltax,
            priority: 100,
            fences: &["eltax"],
            match_fn: formats::etax::is_eltax_xml,
            inspect_fn: formats::etax::inspect_parsed,
        });
        reg.register(BuiltinHandler {
            id: "tax-deduction-cert",
            label: "電子的控除証明書 XML (国税庁標準)",
            kind: DocKind::TaxDeductionCert,
            priority: 110,
            fences: &["tax-deduction", "kojo-xml"],
            match_fn: formats::deduction_cert::is_deduction_cert_xml,
            inspect_fn: formats::deduction_cert::inspect_parsed,
        });
        reg.register(BuiltinHandler {
            id: "etax",
            label: "e-Tax 国税電子申告 XML",
            kind: DocKind::Etax,
            priority: 120,
            fences: &["etax"],
            match_fn: formats::etax::is_etax_xml,
            inspect_fn: formats::etax::inspect_parsed,
        });
        reg.register(BuiltinHandler {
            id: "jp-pint-invoice",
            label: "JP PINT / UBL インボイス",
            kind: DocKind::JpPintInvoice,
            priority: 200,
            fences: &["jp-pint"],
            match_fn: formats::jp_pint::is_jp_pint_xml,
            inspect_fn: formats::jp_pint::inspect_parsed,
        });
        reg.register(BuiltinHandler {
            id: "myna-health-check",
            label: "特定健康診査結果 (HL7 CDA)",
            kind: DocKind::MynaHealthCheck,
            priority: 210,
            fences: &["myna-xml"],
            match_fn: formats::myna::is_health_check_xml,
            inspect_fn: formats::myna::inspect_parsed,
        });
        reg.register(BuiltinHandler {
            id: "fhir-document",
            label: "HL7 FHIR / JP Core 医療文書 XML",
            kind: DocKind::FhirDocument,
            priority: 215,
            fences: &["fhir-xml", "jp-fhir"],
            match_fn: formats::fhir::is_fhir_xml,
            inspect_fn: formats::fhir::inspect_parsed,
        });
        reg.register(BuiltinHandler {
            id: "myna-medical-expense",
            label: "医療費通知 XML",
            kind: DocKind::MynaMedicalExpense,
            priority: 220,
            fences: &["myna-xml"],
            match_fn: formats::myna::is_medical_expense_xml,
            inspect_fn: formats::myna::inspect_parsed,
        });
        reg.register(BuiltinHandler {
            id: "jma-disaster",
            label: "気象庁防災情報 XML",
            kind: DocKind::JmaDisaster,
            priority: 230,
            fences: &["jma-xml"],
            match_fn: formats::jma::is_jma_xml,
            inspect_fn: formats::jma::inspect_parsed,
        });
        reg.register(BuiltinHandler {
            id: "l-alert-commons",
            label: "Lアラート / 公共情報コモンズ",
            kind: DocKind::LAlertCommons,
            priority: 240,
            fences: &["l-alert"],
            match_fn: formats::jma::is_l_alert_xml,
            inspect_fn: formats::jma::inspect_parsed,
        });
        reg.register(BuiltinHandler {
            id: "egov-law",
            label: "e-Gov 法令標準 XML",
            kind: DocKind::EgovLaw,
            priority: 245,
            // Avoid claiming "egov-law" so sorane-mark's built-in egov-law fence is not shadowed.
            fences: &["egov-law-xml", "law-xml"],
            match_fn: formats::egov_law::is_egov_law_xml,
            inspect_fn: formats::egov_law::inspect_parsed,
        });
        reg.register(BuiltinHandler {
            id: "jpo-patent",
            label: "特許庁 / WIPO XML 公報・出願",
            kind: DocKind::JpoPatent,
            priority: 250,
            fences: &["jpo-xml"],
            match_fn: formats::jpo::is_jpo_xml,
            inspect_fn: formats::jpo::inspect_parsed,
        });
        reg.register(BuiltinHandler {
            id: "iso20022",
            label: "ISO 20022 / 全銀 XML",
            kind: DocKind::Iso20022,
            priority: 255,
            fences: &["iso20022", "zengin-xml"],
            match_fn: formats::iso20022::is_iso20022_xml,
            inspect_fn: formats::iso20022::inspect_parsed,
        });
        reg.register(BuiltinHandler {
            id: "cals-ec",
            label: "CALS/EC 電子納品 XML",
            kind: DocKind::CalsEc,
            priority: 260,
            fences: &["cals-xml"],
            match_fn: formats::cals::is_cals_xml,
            inspect_fn: formats::cals::inspect_parsed,
        });
        reg.register(BuiltinHandler {
            id: "moj-touki",
            label: "法務省 登記・供託オンライン申請 XML",
            kind: DocKind::MojTouki,
            priority: 300,
            fences: &["moj-touki", "touki-xml"],
            match_fn: formats::moj_touki::is_moj_touki_xml,
            inspect_fn: formats::moj_touki::inspect_parsed,
        });
        reg.register(BuiltinHandler {
            id: "egov-official",
            label: "e-Gov 電子公文書 / 申請書",
            kind: DocKind::EgovOfficial,
            priority: 400,
            fences: &["egov-xml", "egov-notice"],
            match_fn: formats::egov::is_egov_xml,
            inspect_fn: formats::egov::inspect_xml_parsed,
        });
        reg.register(GenericFallbackHandler);
        reg
    }

    /// Return the lazily initialized static built-in registry.
    pub fn default_builtin() -> &'static Self {
        &BUILTIN_REGISTRY
    }

    /// Register a custom [`XmlFormatHandler`] and re-sort stably by `(priority, registration_order)`.
    pub fn register<H: XmlFormatHandler + 'static>(&mut self, handler: H) -> &mut Self {
        if handler.uses_dom_matcher() {
            self.has_dom_matchers = true;
        }
        let order = self.next_order;
        self.next_order += 1;
        self.handlers.push(RegisteredHandler {
            order,
            handler: Box::new(handler),
        });
        self.handlers
            .sort_by_key(|entry| (entry.handler.priority(), entry.order));
        self
    }

    /// Builder-style variant of [`Self::register`].
    pub fn with_handler<H: XmlFormatHandler + 'static>(mut self, handler: H) -> Self {
        self.register(handler);
        self
    }

    /// Validate and register a parsed [`XmlViewDefinition`].
    pub fn register_view(&mut self, def: XmlViewDefinition) -> Result<&mut Self, GovXmlError> {
        def.validate()?;
        self.register(def);
        Ok(self)
    }

    /// Parse, validate, and register a single JSON [`XmlViewDefinition`] from bytes.
    pub fn register_view_json(&mut self, def_json: &[u8]) -> Result<&mut Self, GovXmlError> {
        if def_json.len() > DEFAULT_MAX_XML_BYTES {
            return Err(GovXmlError::SizeLimit(
                "XML view definition exceeds size limit".into(),
            ));
        }
        let def: XmlViewDefinition = serde_json::from_slice(def_json)
            .map_err(|e| GovXmlError::InvalidDefinition(e.to_string()))?;
        self.register_view(def)
    }

    /// Builder-style variant of [`Self::register_view_json`].
    pub fn with_view_json(mut self, def_json: &[u8]) -> Result<Self, GovXmlError> {
        self.register_view_json(def_json)?;
        Ok(self)
    }

    /// Parse and register either a single JSON view object or a JSON array of view objects.
    pub fn register_views_json_str(&mut self, json_str: &str) -> Result<usize, GovXmlError> {
        if json_str.len() > DEFAULT_MAX_XML_BYTES {
            return Err(GovXmlError::SizeLimit(
                "XML view definition exceeds size limit".into(),
            ));
        }
        let trimmed = json_str.trim();
        if trimmed.is_empty() {
            return Ok(0);
        }
        if trimmed.starts_with('[') {
            let defs: Vec<XmlViewDefinition> = serde_json::from_str(trimmed)
                .map_err(|e| GovXmlError::InvalidDefinition(e.to_string()))?;
            let count = defs.len();
            for def in defs {
                self.register_view(def)?;
            }
            Ok(count)
        } else {
            let def: XmlViewDefinition = serde_json::from_str(trimmed)
                .map_err(|e| GovXmlError::InvalidDefinition(e.to_string()))?;
            self.register_view(def)?;
            Ok(1)
        }
    }

    /// Load and register all `*.json` view files in `dir` in sorted filename order.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn register_views_dir(&mut self, dir: &std::path::Path) -> Result<usize, GovXmlError> {
        let mut paths = Vec::new();
        let read_dir = std::fs::read_dir(dir).map_err(|e| {
            GovXmlError::InvalidDefinition(format!(
                "failed to read views directory '{}': {e}",
                dir.display()
            ))
        })?;
        for entry in read_dir {
            let entry = entry.map_err(|e| {
                GovXmlError::InvalidDefinition(format!(
                    "failed to iterate views directory '{}': {e}",
                    dir.display()
                ))
            })?;
            let path = entry.path();
            if path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            {
                paths.push(path);
            }
        }
        paths.sort();

        let mut total = 0usize;
        for path in paths {
            let text = std::fs::read_to_string(&path).map_err(|e| {
                GovXmlError::InvalidDefinition(format!(
                    "failed to read view file '{}': {e}",
                    path.display()
                ))
            })?;
            total += self.register_views_json_str(&text).map_err(|e| {
                GovXmlError::InvalidDefinition(format!(
                    "invalid view file '{}': {e}",
                    path.display()
                ))
            })?;
        }
        Ok(total)
    }

    /// Iterate over registered handlers in dispatch order.
    pub fn handlers(&self) -> impl Iterator<Item = &dyn XmlFormatHandler> {
        self.handlers.iter().map(|entry| entry.handler.as_ref())
    }

    /// Return true if `"gov-xml"` or any registered handler claims the given fence language.
    pub fn supports_fence_language(&self, lang: &str) -> bool {
        let lower = lang.trim().to_ascii_lowercase();
        if lower == "gov-xml" {
            return true;
        }
        self.handlers
            .iter()
            .any(|entry| entry.handler.matches_fence_language(&lower))
    }

    /// Detect the [`DocKind`] from raw XML or ZIP bytes using priority-ordered handlers.
    pub fn detect_kind(&self, bytes: &[u8]) -> Option<DocKind> {
        if bytes.is_empty() {
            return None;
        }
        #[cfg(feature = "zip")]
        if crate::zip::is_zip_bytes(bytes) {
            if formats::egov::is_egov_zip(bytes) {
                return Some(DocKind::EgovPackage);
            }
            return None;
        }
        if bytes.len() > DEFAULT_MAX_XML_BYTES {
            return None;
        }
        if !self.has_dom_matchers {
            return self
                .handlers
                .iter()
                .find(|entry| entry.handler.matches_bytes(bytes))
                .map(|entry| entry.handler.doc_kind());
        }

        if let Ok(prepared) = PreparedXml::from_bytes(bytes)
            && let Ok(parsed) = prepared.parse(bytes)
        {
            return self
                .handlers
                .iter()
                .find(|entry| entry.handler.matches_parsed(&parsed))
                .map(|entry| entry.handler.doc_kind());
        }

        self.handlers
            .iter()
            .find(|entry| entry.handler.matches_bytes(bytes))
            .map(|entry| entry.handler.doc_kind())
    }

    /// Inspect raw XML or ZIP bytes using the highest-priority matching handler.
    pub fn inspect(&self, bytes: &[u8]) -> Result<GovDocument, GovXmlError> {
        if bytes.is_empty() {
            return Err(GovXmlError::XmlParse("empty input".into()));
        }
        #[cfg(feature = "zip")]
        if crate::zip::is_zip_bytes(bytes) {
            return formats::egov::inspect_zip_with_registry(bytes, self);
        }
        #[cfg(not(feature = "zip"))]
        if bytes.starts_with(b"PK\x03\x04") {
            return Err(GovXmlError::Unsupported(
                "ZIP support is disabled (enable the 'zip' feature)".into(),
            ));
        }

        let prepared = PreparedXml::from_bytes(bytes)?;
        let parsed = prepared.parse(bytes)?;
        let entry = self
            .handlers
            .iter()
            .find(|e| e.handler.matches_parsed(&parsed))
            .ok_or_else(|| GovXmlError::XmlParse("input is not recognized as XML or ZIP".into()))?;
        let mut doc = entry.handler.inspect_parsed(&parsed)?;
        if doc.format_id.is_none() {
            doc.format_id = Some(entry.handler.id().to_owned());
        }
        Ok(doc)
    }

    /// Inspect XML sourced from a Markdown code fence with language `lang`.
    pub fn inspect_for_fence(&self, lang: &str, bytes: &[u8]) -> Result<GovDocument, GovXmlError> {
        let lower = lang.trim().to_ascii_lowercase();
        if lower == "gov-xml" {
            return self.inspect(bytes);
        }
        if bytes.is_empty() {
            return Err(GovXmlError::XmlParse("empty input".into()));
        }
        let prepared = PreparedXml::from_bytes(bytes)?;
        let parsed = prepared.parse(bytes)?;

        let owners: Vec<&RegisteredHandler> = self
            .handlers
            .iter()
            .filter(|entry| {
                entry.handler.id() != "generic-xml" && entry.handler.matches_fence_language(&lower)
            })
            .collect();

        let selected = owners
            .iter()
            .copied()
            .find(|entry| entry.handler.matches_parsed(&parsed))
            .or_else(|| {
                if owners.len() == 1 {
                    let owner = owners[0];
                    let has_higher_match = self.handlers.iter().any(|entry| {
                        (entry.handler.priority(), entry.order)
                            < (owner.handler.priority(), owner.order)
                            && entry.handler.matches_parsed(&parsed)
                    });
                    if !has_higher_match {
                        return Some(owner);
                    }
                }
                None
            })
            .or_else(|| {
                self.handlers
                    .iter()
                    .find(|entry| entry.handler.matches_parsed(&parsed))
            })
            .ok_or_else(|| GovXmlError::XmlParse("input is not recognized as XML or ZIP".into()))?;

        let mut doc = selected.handler.inspect_parsed(&parsed)?;
        if doc.format_id.is_none() {
            doc.format_id = Some(selected.handler.id().to_owned());
        }
        Ok(doc)
    }
}

struct BuiltinHandler {
    id: &'static str,
    label: &'static str,
    kind: DocKind,
    priority: u16,
    fences: &'static [&'static str],
    match_fn: fn(&[u8]) -> bool,
    inspect_fn: fn(&ParsedXml<'_>) -> Result<GovDocument, GovXmlError>,
}

impl XmlFormatHandler for BuiltinHandler {
    fn id(&self) -> &str {
        self.id
    }

    fn label(&self) -> &str {
        self.label
    }

    fn doc_kind(&self) -> DocKind {
        self.kind
    }

    fn priority(&self) -> u16 {
        self.priority
    }

    fn fence_languages(&self) -> &[&str] {
        self.fences
    }

    fn matches_bytes(&self, bytes: &[u8]) -> bool {
        (self.match_fn)(bytes)
    }

    fn inspect_parsed(&self, parsed: &ParsedXml<'_>) -> Result<GovDocument, GovXmlError> {
        (self.inspect_fn)(parsed)
    }
}

struct GenericFallbackHandler;

impl XmlFormatHandler for GenericFallbackHandler {
    fn id(&self) -> &str {
        "generic-xml"
    }

    fn label(&self) -> &str {
        "XML 文書"
    }

    fn doc_kind(&self) -> DocKind {
        DocKind::GenericXml
    }

    fn priority(&self) -> u16 {
        1000
    }

    fn fence_languages(&self) -> &[&str] {
        &["gov-xml"]
    }

    fn matches_bytes(&self, bytes: &[u8]) -> bool {
        crate::xml_util::looks_like_xml(bytes)
    }

    fn inspect_parsed(&self, parsed: &ParsedXml<'_>) -> Result<GovDocument, GovXmlError> {
        formats::generic::inspect_parsed(parsed)
    }
}
