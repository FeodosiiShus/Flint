use gpui::SharedString;
use language::{
    CachedLspAdapter, Diagnostic, DiagnosticEntry, DiagnosticMessage, PointUtf16, Unclipped,
    range_from_lsp,
};
use lsp::{CodeDescription, DiagnosticRelatedInformation, Uri};

/// Fields shared by every related-information entry of one primary diagnostic,
/// built once before the loop over its related information.
pub(super) struct RelatedInfoDiagnostic<'a> {
    pub(super) primary: &'a Diagnostic,
    pub(super) uri: &'a Uri,
    pub(super) adapter: Option<&'a CachedLspAdapter>,
}

pub(super) fn related_info_diagnostic_entry(
    shared: &RelatedInfoDiagnostic<'_>,
    lsp_diagnostic: &lsp::Diagnostic,
    info: &DiagnosticRelatedInformation,
) -> Option<DiagnosticEntry<Unclipped<PointUtf16>>> {
    let primary = shared.primary;
    if info.location.uri != *shared.uri || info.message.is_empty() {
        return None;
    }
    Some(DiagnosticEntry {
        range: range_from_lsp(info.location.range),
        related_information: None,
        diagnostic: Diagnostic {
            source: primary.source.clone(),
            source_kind: primary.source_kind,
            code: primary.code.clone(),
            code_description: lsp_diagnostic
                .code_description
                .as_ref()
                .and_then(|d: &CodeDescription| d.href.clone()),
            severity: lsp::DiagnosticSeverity::INFORMATION,
            message: DiagnosticMessage::plain_with_adapter_markdown(
                info.message.trim(),
                shared
                    .adapter
                    .and_then(|adapter| adapter.diagnostic_message_to_markdown(&info.message))
                    .map(SharedString::from),
            ),
            group_id: primary.group_id,
            is_primary: false,
            is_disk_based: primary.is_disk_based,
            is_unnecessary: false,
            underline: primary.underline,
            data: primary.data.clone(),
            registration_id: primary.registration_id.clone(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use language::{DiagnosticSeverity, DiagnosticSourceKind};
    use lsp::{DiagnosticRelatedInformation, Location, NumberOrString, Position, Range};

    fn uri(path: &str) -> Uri {
        Uri::from_file_path(path).expect("test path is a valid file path")
    }

    fn primary() -> Diagnostic {
        Diagnostic {
            source: Some("test-source".to_string()),
            registration_id: Some(SharedString::from("test-registration")),
            code: Some(NumberOrString::String("E123".to_string())),
            source_kind: DiagnosticSourceKind::Pushed,
            group_id: 7,
            is_disk_based: true,
            underline: false,
            data: Some(serde_json::json!({"key": "value"})),
            ..Diagnostic::default()
        }
    }

    fn lsp_diagnostic() -> lsp::Diagnostic {
        lsp::Diagnostic {
            code: Some(NumberOrString::Number(42)),
            code_description: Some(CodeDescription {
                href: Some(uri("/help")),
            }),
            source: Some("other-source".to_string()),
            data: Some(serde_json::json!("other")),
            ..lsp::Diagnostic::default()
        }
    }

    #[test]
    fn related_info_entry_copies_shared_fields_from_primary() {
        let primary = primary();
        let shared = RelatedInfoDiagnostic {
            primary: &primary,
            uri: &uri("/dir/a.rs"),
            adapter: None,
        };
        let info = DiagnosticRelatedInformation {
            location: Location {
                uri: uri("/dir/a.rs"),
                range: Range::new(Position::new(1, 2), Position::new(3, 4)),
            },
            message: "  hint text  ".to_string(),
        };

        let entry = related_info_diagnostic_entry(&shared, &lsp_diagnostic(), &info)
            .expect("related information in the same file with a message yields an entry");

        assert_eq!(entry.range, range_from_lsp(info.location.range));
        assert_eq!(entry.related_information, None);
        assert_eq!(entry.diagnostic.source.as_deref(), Some("test-source"));
        assert_eq!(entry.diagnostic.source_kind, DiagnosticSourceKind::Pushed);
        assert_eq!(
            entry.diagnostic.code,
            Some(NumberOrString::String("E123".to_string()))
        );
        assert_eq!(
            entry
                .diagnostic
                .code_description
                .map(|href| href.to_string()),
            Some(uri("/help").to_string())
        );
        assert_eq!(entry.diagnostic.severity, DiagnosticSeverity::INFORMATION);
        assert_eq!(entry.diagnostic.message.as_str(), "hint text");
        assert_eq!(entry.diagnostic.group_id, 7);
        assert!(!entry.diagnostic.is_primary);
        assert!(entry.diagnostic.is_disk_based);
        assert!(!entry.diagnostic.is_unnecessary);
        assert!(!entry.diagnostic.underline);
        assert_eq!(
            entry.diagnostic.data,
            Some(serde_json::json!({"key": "value"}))
        );
        assert_eq!(
            entry.diagnostic.registration_id.as_deref(),
            Some("test-registration")
        );
    }

    #[test]
    fn related_info_entry_skips_other_files_and_empty_messages() {
        let primary = primary();
        let document_uri = uri("/dir/a.rs");
        let shared = RelatedInfoDiagnostic {
            primary: &primary,
            uri: &document_uri,
            adapter: None,
        };

        let other_file = DiagnosticRelatedInformation {
            location: Location {
                uri: uri("/dir/b.rs"),
                range: Range::new(Position::new(0, 0), Position::new(0, 1)),
            },
            message: "hint".to_string(),
        };
        assert!(related_info_diagnostic_entry(&shared, &lsp_diagnostic(), &other_file).is_none());

        let empty_message = DiagnosticRelatedInformation {
            location: Location {
                uri: document_uri.clone(),
                range: Range::new(Position::new(0, 0), Position::new(0, 1)),
            },
            message: String::new(),
        };
        assert!(
            related_info_diagnostic_entry(&shared, &lsp_diagnostic(), &empty_message).is_none()
        );
    }
}
