// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(any(test, all(feature = "wasm", target_arch = "wasm32")))]
use pulldown_cmark::{CodeBlockKind, Event, Tag, TagEnd};

#[cfg(any(test, all(feature = "wasm", target_arch = "wasm32")))]
use crate::{MetadataError, RenderOptions, citations::Plan};

pub(crate) fn fence_key(table_depth: usize, event_start: Option<usize>) -> String {
    match (table_depth, event_start) {
        (0, None) => "ext:0".to_owned(),
        (0, Some(pos)) => format!("pos:{pos}"),
        (depth, None) => format!("nested:{depth}:ext:0"),
        (depth, Some(pos)) => format!("nested:{depth}:{pos}"),
    }
}

#[cfg(any(test, all(feature = "wasm", target_arch = "wasm32")))]
struct ScannedFence {
    key: String,
    offset: usize,
    module: Option<&'static str>,
    language: String,
    info: String,
    source: String,
}

#[cfg(any(test, all(feature = "wasm", target_arch = "wasm32")))]
fn scan_fence_requests(
    source: &str,
    options: &RenderOptions,
    module_only: bool,
) -> Result<Vec<ScannedFence>, MetadataError> {
    let (metadata, body, review) = crate::publication::prepare(source, options, true)?;
    let normalized = crate::myst::normalize(&body.text);
    let mut events = super::document_events(&normalized.text);
    if review.mark_events(&mut events, &normalized).is_err() {
        return Ok(Vec::new());
    }
    let plan = Plan::new(
        &events,
        &normalized.text,
        metadata.as_ref(),
        options,
        |offset| body.original(normalized.original(offset)),
    );
    let mut requests: Vec<_> = plan
        .inputs
        .into_iter()
        .map(|input| {
            let language = input
                .info
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_owned();
            ScannedFence {
                key: fence_key(0, input.event_start),
                offset: input.offset,
                module: Some(crate::fence::FenceModule::References.name()),
                language,
                info: input.info,
                source: input.source,
            }
        })
        .collect();
    let norm_source = normalized.text.as_ref();
    let mut events = events.into_iter();
    while let Some((event, range)) = events.next() {
        let Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) = event else {
            continue;
        };
        let mut content = String::new();
        for (event, _) in events.by_ref() {
            match event {
                Event::Text(text) => content.push_str(&text),
                Event::End(TagEnd::CodeBlock) => break,
                _ => {}
            }
        }
        let language = info.split_whitespace().next().unwrap_or_default();
        let module = crate::fence::FenceModule::for_info(&info);
        if module_only {
            let Some(module) = module else {
                continue;
            };
            if module == crate::fence::FenceModule::References {
                continue;
            }
        } else {
            let generated_myst = normalized.is_generated_fence(range.start);
            if (generated_myst && matches!(language, crate::myst::FIGURE | crate::myst::MATH))
                || matches!(language, "math" | "latex" | "tex")
                || crate::bibliography::is_academic_fence(language)
                || (language == crate::bibliography::LEGACY
                    && norm_source[..range.start].trim().is_empty())
            {
                continue;
            }
        }
        requests.push(ScannedFence {
            key: fence_key(0, Some(range.start)),
            offset: body.original(normalized.original(range.start)),
            module: module.map(crate::fence::FenceModule::name),
            language: language.to_owned(),
            info: info.into_string(),
            source: content,
        });
    }
    requests.sort_by_key(|request| request.offset);
    Ok(requests)
}

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
#[derive(serde::Serialize)]
pub(crate) struct FenceRequest {
    key: String,
    offset: usize,
    module: &'static str,
    info: String,
    source: String,
}

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
pub(crate) fn fence_requests(
    source: &str,
    options: &RenderOptions,
) -> Result<Vec<FenceRequest>, MetadataError> {
    Ok(scan_fence_requests(source, options, true)?
        .into_iter()
        .map(|item| FenceRequest {
            key: item.key,
            offset: item.offset,
            module: item.module.expect("module request has module name"),
            info: item.info,
            source: item.source,
        })
        .collect())
}

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
#[derive(serde::Serialize)]
pub(crate) struct AllFenceRequest {
    key: String,
    offset: usize,
    module: Option<&'static str>,
    language: String,
    info: String,
    source: String,
}

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
pub(crate) fn all_fence_requests(
    source: &str,
    options: &RenderOptions,
) -> Result<Vec<AllFenceRequest>, MetadataError> {
    Ok(scan_fence_requests(source, options, false)?
        .into_iter()
        .map(|item| AllFenceRequest {
            key: item.key,
            offset: item.offset,
            module: item.module,
            language: item.language,
            info: item.info,
            source: item.source,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_fence_requests_filters_module_and_all_fences() {
        let source = "```mermaid\ngraph TD; A-->B\n```\n\n```rust\nfn main() {}\n```\n\n$$x^2$$\n";
        let options = RenderOptions::default();

        let module_only =
            scan_fence_requests(source, &options, true).expect("module-only scan should succeed");
        assert_eq!(module_only.len(), 1);
        assert_eq!(module_only[0].language, "mermaid");
        assert_eq!(module_only[0].module, Some("diagrams"));
        assert!(!module_only[0].key.is_empty());
        assert_eq!(module_only[0].info, "mermaid");
        assert_eq!(module_only[0].source, "graph TD; A-->B\n");

        let all =
            scan_fence_requests(source, &options, false).expect("all-fence scan should succeed");
        let langs: Vec<&str> = all.iter().map(|item| item.language.as_str()).collect();
        assert_eq!(langs, vec!["mermaid", "rust"]);
        assert_eq!(all[0].key, module_only[0].key);
        assert_eq!(all[1].module, None);
        assert_eq!(all[1].info, "rust");
        assert_eq!(all[1].source, "fn main() {}\n");
        assert_ne!(all[1].key, all[0].key);
        assert!(all[1].offset > all[0].offset);
    }
}
