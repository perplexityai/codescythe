use super::*;

#[derive(Default)]
pub(super) struct ExportUsageIndex {
    considered: HashMap<ExportUsageKey, Vec<ExportImportExplanation>>,
    skipped: HashMap<ExportUsageKey, Vec<SkippedImporterExplanation>>,
}

pub(super) fn build_export_usage_index(
    files: &mut FileCache,
    resolver: &ModuleResolver,
    used_files: &UsedFiles,
    entry_indexes: &HashSet<usize>,
    test_file_indexes: &TestFiles,
    target_filter: Option<&HashSet<usize>>,
) -> Result<ExportUsageIndex> {
    let mut usage = ExportUsageIndex::default();
    for index in 0..files.paths.len() {
        let Ok(file) = files.try_get(index) else {
            continue;
        };
        let file = file.clone();
        let skip_reason = if test_file_indexes.contains(&index) {
            Some(TEST_FILE_LEAF_REASON)
        } else if !used_files.contains(&index) && !entry_indexes.contains(&index) {
            Some(ExplanationReasonCode::ImporterUnreachable)
        } else {
            None
        };

        for import in &file.imports {
            let Some(imported) = &import.imported else {
                continue;
            };
            if let ImportResolution::Project(target) = resolver.resolve(&file, &import.source)? {
                let mut reason = ExplanationReasonCode::NamedImport;
                let mut skip_reason = skip_reason;
                let internal_target = if skip_reason == Some(TEST_FILE_LEAF_REASON) {
                    internal_export_target(files, resolver, target, imported)?
                } else {
                    None
                };
                let target = if let Some((internal_target, internal_name)) = internal_target {
                    reason = ExplanationReasonCode::TestImportOfInternalExport;
                    skip_reason = None;
                    add_export_usage(
                        &mut usage,
                        target_filter,
                        internal_target,
                        &internal_name,
                        &file.relative,
                        &import.source,
                        reason,
                        skip_reason,
                    );
                    continue;
                } else {
                    target
                };
                add_export_usage(
                    &mut usage,
                    target_filter,
                    target,
                    imported,
                    &file.relative,
                    &import.source,
                    reason,
                    skip_reason,
                );
            }
        }

        for (local, member) in &file.member_uses {
            let Some(source) = file.namespace_imports.get(local) else {
                continue;
            };
            if let ImportResolution::Project(target) = resolver.resolve(&file, source)? {
                let mut reason = ExplanationReasonCode::NamespaceMemberAccess;
                let mut skip_reason = skip_reason;
                if skip_reason == Some(TEST_FILE_LEAF_REASON)
                    && let Some((internal_target, internal_name)) =
                        internal_export_target(files, resolver, target, member)?
                {
                    reason = ExplanationReasonCode::TestNamespaceAccessOfInternalExport;
                    skip_reason = None;
                    add_export_usage(
                        &mut usage,
                        target_filter,
                        internal_target,
                        &internal_name,
                        &file.relative,
                        source,
                        reason,
                        skip_reason,
                    );
                    continue;
                }
                add_export_usage(
                    &mut usage,
                    target_filter,
                    target,
                    member,
                    &file.relative,
                    source,
                    reason,
                    skip_reason,
                );
            }
        }

        for export in file.exports.values() {
            if let (Some(source), Some(name)) = (&export.reexport_source, &export.reexport_name)
                && let ImportResolution::Project(target) = resolver.resolve(&file, source)?
            {
                add_export_usage(
                    &mut usage,
                    target_filter,
                    target,
                    name,
                    &file.relative,
                    source,
                    ExplanationReasonCode::ReExport,
                    skip_reason,
                );
            }
        }

        for source in &file.dynamic_imports {
            if let ImportResolution::Project(target) = resolver.resolve(&file, source)? {
                add_all_export_usage(
                    files,
                    resolver,
                    &mut usage,
                    target_filter,
                    target,
                    &file.relative,
                    source,
                    ExplanationReasonCode::DynamicImportMarksAllExports,
                    skip_reason,
                    Some(ExplanationReasonCode::TestDynamicImportOfInternalExport),
                )?;
            }
        }

        for source in &file.reexport_all {
            if let ImportResolution::Project(target) = resolver.resolve(&file, source)? {
                add_all_export_usage(
                    files,
                    resolver,
                    &mut usage,
                    target_filter,
                    target,
                    &file.relative,
                    source,
                    ExplanationReasonCode::ExportStarMarksAllExports,
                    skip_reason,
                    Some(ExplanationReasonCode::TestExportStarImportOfInternalExport),
                )?;
            }
        }
    }
    Ok(usage)
}

fn add_all_export_usage(
    files: &mut FileCache,
    resolver: &ModuleResolver,
    usage: &mut ExportUsageIndex,
    target_filter: Option<&HashSet<usize>>,
    target: usize,
    importer: &str,
    specifier: &str,
    reason: ExplanationReasonCode,
    skip_reason: Option<ExplanationReasonCode>,
    internal_test_reason: Option<ExplanationReasonCode>,
) -> Result<()> {
    if skip_reason != Some(TEST_FILE_LEAF_REASON)
        && target_filter.is_some_and(|filter| !filter.contains(&target))
    {
        return Ok(());
    }
    let export_names = files
        .try_get(target)
        .map(|file| file.exports.keys().cloned().collect::<Vec<_>>())
        .unwrap_or_default();
    for export_name in export_names {
        let mut target = target;
        let mut export_name = export_name;
        let mut reason = reason;
        let mut skip_reason = skip_reason;
        if skip_reason == Some(TEST_FILE_LEAF_REASON)
            && let Some((internal_target, internal_name)) =
                internal_export_target(files, resolver, target, &export_name)?
            && let Some(internal_test_reason) = internal_test_reason
        {
            target = internal_target;
            export_name = internal_name;
            reason = internal_test_reason;
            skip_reason = None;
        }
        add_export_usage(
            usage,
            target_filter,
            target,
            &export_name,
            importer,
            specifier,
            reason,
            skip_reason,
        );
    }
    Ok(())
}

fn add_export_usage(
    usage: &mut ExportUsageIndex,
    target_filter: Option<&HashSet<usize>>,
    target: usize,
    symbol: &str,
    importer: &str,
    specifier: &str,
    reason: ExplanationReasonCode,
    skip_reason: Option<ExplanationReasonCode>,
) {
    if target_filter.is_some_and(|filter| !filter.contains(&target)) {
        return;
    }
    let key = (target, symbol.to_string());
    if let Some(skip_reason) = skip_reason {
        usage
            .skipped
            .entry(key)
            .or_default()
            .push(SkippedImporterExplanation {
                importer: importer.to_string(),
                specifier: specifier.to_string(),
                reason: ExplanationReason::new(skip_reason),
            });
    } else {
        usage
            .considered
            .entry(key)
            .or_default()
            .push(ExportImportExplanation {
                importer: importer.to_string(),
                specifier: specifier.to_string(),
                reason: ExplanationReason::new(reason),
            });
    }
}

pub(super) fn add_export_explanations(
    issues: &mut Issues,
    files: &FileCache,
    used_files: &UsedFiles,
    usage: &ExportUsageIndex,
    aliases: &[AliasMapping],
    ignored: &BTreeMap<String, IgnoredUnresolvedImportsByPattern>,
) {
    let compiled_ignored = CompiledIgnoredUnresolved::new(ignored);
    for (relative, exports) in &mut issues.exports {
        let Some(index) = files.index_by_relative(relative) else {
            continue;
        };
        let ignored_for_file = compiled_ignored.for_file(relative, aliases);
        for issue in exports.values_mut() {
            issue.explanation = Some(export_explanation(
                relative,
                index,
                &issue.symbol,
                issue.internal,
                used_files,
                usage,
                ignored_for_file.clone(),
            ));
        }
    }
}

pub(super) fn explain_requested_export(
    request: &ExplainExportRequest,
    files: &mut FileCache,
    issues: &Issues,
    used_files: &UsedFiles,
    usage: Option<&ExportUsageIndex>,
    aliases: &[AliasMapping],
    ignored: &BTreeMap<String, IgnoredUnresolvedImportsByPattern>,
) -> Result<ExplainExportResult> {
    let Some(index) = files.index_by_relative(&request.file) else {
        return Ok(ExplainExportResult {
            exporting_file: request.file.clone(),
            symbol: request.symbol.clone(),
            status: ExplainExportStatus::FileNotFound,
            reason: ExplanationReason::new(ExplanationReasonCode::FileOutsideProject),
            explanation: None,
        });
    };

    let file = match files.try_get(index) {
        Ok(file) => file,
        Err(error) => {
            return Ok(ExplainExportResult {
                exporting_file: request.file.clone(),
                symbol: request.symbol.clone(),
                status: ExplainExportStatus::FileUnused,
                reason: ExplanationReason::with_detail(
                    ExplanationReasonCode::FileUnparseable,
                    error,
                ),
                explanation: None,
            });
        }
    };
    let Some(export) = file.exports.get(&request.symbol) else {
        return Ok(ExplainExportResult {
            exporting_file: request.file.clone(),
            symbol: request.symbol.clone(),
            status: ExplainExportStatus::SymbolNotExported,
            reason: ExplanationReason::new(ExplanationReasonCode::SymbolNotExported),
            explanation: None,
        });
    };
    let internal = export.internal;

    let usage = usage.expect("export usage is built when explain_export is requested");
    let compiled_ignored = CompiledIgnoredUnresolved::new(ignored);
    let ignored_for_file = compiled_ignored.for_file(&request.file, aliases);
    Ok(build_export_result(
        &request.file,
        index,
        &request.symbol,
        internal,
        issues,
        used_files,
        usage,
        ignored_for_file,
    ))
}

/// Symbol reported for a matched file that fails to parse, so a bulk report
/// never drops a file silently.
pub(super) const UNPARSEABLE_FILE_SYMBOL: &str = "*";

/// Resolves all project files at or under `selector` in deterministic sorted order.
pub(super) fn select_files_under(files: &FileCache, selector: &str) -> Result<Vec<(String, usize)>> {
    let prefix = explain_selector_prefix(&files.cwd, selector)?;
    let mut matched = (0..files.paths.len())
        .map(|index| (files.relative(index), index))
        .filter(|(relative, _)| {
            prefix.is_empty()
                || relative == &prefix
                || relative
                    .strip_prefix(prefix.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        })
        .collect::<Vec<_>>();
    if matched.is_empty() {
        anyhow::bail!("--explain-exports {selector:?} matched no project files");
    }
    matched.sort();
    Ok(matched)
}

/// Explains every export of every matched project file using the usage index
/// built once for the whole analysis.
pub(super) fn explain_exports_under(
    matched: &[(String, usize)],
    files: &mut FileCache,
    issues: &Issues,
    used_files: &UsedFiles,
    usage: Option<&ExportUsageIndex>,
    aliases: &[AliasMapping],
    ignored: &BTreeMap<String, IgnoredUnresolvedImportsByPattern>,
) -> Result<Vec<ExplainExportResult>> {
    let usage = usage.expect("export usage is built when explain_exports is requested");
    let compiled_ignored = CompiledIgnoredUnresolved::new(ignored);
    let mut results = Vec::new();
    for (relative, index) in matched {
        let ignored_for_file = compiled_ignored.for_file(relative, aliases);
        match files.try_get(*index) {
            Ok(file) => {
                let exports = file
                    .exports
                    .iter()
                    .map(|(symbol, info)| (symbol.clone(), info.internal))
                    .collect::<Vec<_>>();
                for (symbol, internal) in exports {
                    results.push(build_export_result(
                        relative,
                        *index,
                        &symbol,
                        internal,
                        issues,
                        used_files,
                        usage,
                        ignored_for_file.clone(),
                    ));
                }
            }
            Err(error) => {
                results.push(ExplainExportResult {
                    exporting_file: relative.clone(),
                    symbol: UNPARSEABLE_FILE_SYMBOL.to_string(),
                    status: ExplainExportStatus::FileUnused,
                    reason: ExplanationReason::with_detail(
                        ExplanationReasonCode::FileUnparseable,
                        error,
                    ),
                    explanation: None,
                });
            }
        }
    }
    Ok(results)
}

fn explain_selector_prefix(cwd: &Path, selector: &str) -> Result<String> {
    if selector.trim().is_empty() {
        anyhow::bail!("--explain-exports selector must not be empty");
    }
    let slash_normalized = selector.replace('\\', "/");
    let raw = Path::new(&slash_normalized);
    let resolved = if raw.is_absolute() {
        normalize_path(raw)
    } else {
        normalize_path(&cwd.join(raw))
    };
    let relative = resolved.strip_prefix(cwd).map_err(|_| {
        anyhow::anyhow!("--explain-exports {selector:?} is outside project root")
    })?;
    Ok(relative
        .to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string())
}

#[allow(clippy::too_many_arguments)]
fn build_export_result(
    relative: &str,
    index: usize,
    symbol: &str,
    internal: bool,
    issues: &Issues,
    used_files: &UsedFiles,
    usage: &ExportUsageIndex,
    ignored_for_file: Vec<IgnoredUnresolvedImportSample>,
) -> ExplainExportResult {
    let explanation = export_explanation(
        relative,
        index,
        symbol,
        internal,
        used_files,
        usage,
        ignored_for_file,
    );
    let status = if issues
        .exports
        .get(relative)
        .is_some_and(|exports| exports.contains_key(symbol))
    {
        ExplainExportStatus::Dead
    } else if issues.files.contains_key(relative) {
        ExplainExportStatus::FileUnused
    } else {
        ExplainExportStatus::Alive
    };
    let reason = match status {
        ExplainExportStatus::Alive => {
            if explanation.importers_considered.is_empty() {
                ExplanationReason::new(ExplanationReasonCode::EntryPublicFileSemantics)
            } else if explanation.importers_considered.iter().any(|importer| {
                matches!(
                    importer.reason.code,
                    ExplanationReasonCode::TestImportOfInternalExport
                        | ExplanationReasonCode::TestNamespaceAccessOfInternalExport
                        | ExplanationReasonCode::TestDynamicImportOfInternalExport
                        | ExplanationReasonCode::TestImportMetaGlobOfInternalExport
                        | ExplanationReasonCode::TestExportStarImportOfInternalExport
                )
            }) {
                ExplanationReason::new(ExplanationReasonCode::InternalExportUsedByTests)
            } else {
                ExplanationReason::new(ExplanationReasonCode::ReachableImporters)
            }
        }
        ExplainExportStatus::Dead => {
            ExplanationReason::new(ExplanationReasonCode::NoReachableImporters)
        }
        ExplainExportStatus::FileUnused => {
            ExplanationReason::new(ExplanationReasonCode::ExportingFileUnreachable)
        }
        ExplainExportStatus::FileNotFound | ExplainExportStatus::SymbolNotExported => {
            unreachable!("handled before explanation")
        }
    };

    ExplainExportResult {
        exporting_file: relative.to_string(),
        symbol: symbol.to_string(),
        status,
        reason,
        explanation: Some(explanation),
    }
}

fn export_explanation(
    relative: &str,
    index: usize,
    symbol: &str,
    internal: bool,
    used_files: &UsedFiles,
    usage: &ExportUsageIndex,
    ignored_unresolved_imports_that_might_have_pointed_at_this_file: Vec<
        IgnoredUnresolvedImportSample,
    >,
) -> ExportExplanation {
    let mut importers_considered = usage
        .considered
        .get(&(index, symbol.to_string()))
        .cloned()
        .unwrap_or_default();
    importers_considered.sort();
    importers_considered.dedup();

    let mut importers_skipped = usage
        .skipped
        .get(&(index, symbol.to_string()))
        .cloned()
        .unwrap_or_default();
    importers_skipped.sort();
    importers_skipped.dedup();

    ExportExplanation {
        exporting_file: relative.to_string(),
        symbol: symbol.to_string(),
        internal,
        file_reachable: used_files.contains(&index),
        importers_considered,
        importers_skipped,
        ignored_unresolved_imports_that_might_have_pointed_at_this_file,
    }
}

struct CompiledIgnoredUnresolved<'a> {
    patterns: Vec<(globset::GlobMatcher, &'a IgnoredUnresolvedImportsByPattern)>,
    by_specifier: BTreeMap<&'a str, Vec<&'a IgnoredUnresolvedImportSample>>,
}

impl<'a> CompiledIgnoredUnresolved<'a> {
    fn new(ignored: &'a BTreeMap<String, IgnoredUnresolvedImportsByPattern>) -> Self {
        let mut patterns = Vec::with_capacity(ignored.len());
        let mut by_specifier: BTreeMap<&'a str, Vec<&'a IgnoredUnresolvedImportSample>> =
            BTreeMap::new();
        for ignored_by_pattern in ignored.values() {
            if let Ok(glob) = Glob::new(&ignored_by_pattern.pattern) {
                patterns.push((glob.compile_matcher(), ignored_by_pattern));
            }
            for sample in &ignored_by_pattern.samples {
                by_specifier
                    .entry(sample.specifier.as_str())
                    .or_default()
                    .push(sample);
            }
        }
        Self {
            patterns,
            by_specifier,
        }
    }

    fn for_file(
        &self,
        relative: &str,
        aliases: &[AliasMapping],
    ) -> Vec<IgnoredUnresolvedImportSample> {
        let candidates = alias_specifier_candidates(relative, aliases);
        if candidates.is_empty() {
            return Vec::new();
        }

        let mut samples = BTreeSet::new();
        for (matcher, ignored_by_pattern) in &self.patterns {
            if candidates
                .iter()
                .any(|candidate| matcher.is_match(candidate.as_str()))
            {
                for sample in &ignored_by_pattern.samples {
                    samples.insert(sample.clone());
                }
            }
        }
        for candidate in &candidates {
            for (specifier, matched_samples) in self.by_specifier.range(candidate.as_str()..) {
                if !specifier.starts_with(candidate.as_str()) {
                    break;
                }
                for sample in matched_samples {
                    samples.insert((*sample).clone());
                }
            }
        }
        samples.into_iter().collect()
    }
}

pub fn ignored_unresolved_patterns_for_file(
    relative: &str,
    cwd: &Path,
    config: &CodescytheConfig,
    ignored: &BTreeMap<String, IgnoredUnresolvedImportsByPattern>,
) -> Result<Vec<String>> {
    let aliases = source_alias_mappings(cwd, config)?;
    let candidates = alias_specifier_candidates(relative, &aliases);
    let mut patterns = Vec::new();
    for pattern in ignored.keys() {
        let matcher = Glob::new(pattern)
            .with_context(|| format!("invalid glob pattern {pattern:?}"))?
            .compile_matcher();
        if candidates
            .iter()
            .any(|candidate| matcher.is_match(candidate))
        {
            patterns.push(pattern.clone());
        }
    }
    Ok(patterns)
}

fn alias_specifier_candidates(relative: &str, aliases: &[AliasMapping]) -> Vec<String> {
    let mut candidates = BTreeSet::new();
    for alias in aliases {
        for value in &alias.values {
            if let Some(candidate) = alias_specifier_candidate(relative, &alias.key, value) {
                candidates.insert(candidate.clone());
                candidates.insert(strip_known_extension(&candidate).to_string());
            }
        }
    }
    candidates.into_iter().collect()
}

fn alias_specifier_candidate(relative: &str, key: &str, value: &str) -> Option<String> {
    let wildcard = value.find('*')?;
    let before = normalize_alias_target(&value[..wildcard]);
    let after = normalize_alias_target(&value[wildcard + 1..]);
    let relative = relative.replace('\\', "/");
    let tail = relative.strip_prefix(&before)?.strip_suffix(&after)?;

    if let Some(key_wildcard) = key.find('*') {
        Some(format!(
            "{}{}{}",
            &key[..key_wildcard],
            tail,
            &key[key_wildcard + 1..]
        ))
    } else {
        Some(key.to_string())
    }
}

fn normalize_alias_target(value: &str) -> String {
    value
        .trim_start_matches("./")
        .trim_start_matches('/')
        .replace('\\', "/")
}

fn strip_known_extension(value: &str) -> &str {
    for extension in [".tsx", ".ts", ".mts", ".cts", ".jsx", ".js", ".mjs", ".cjs"] {
        if let Some(stripped) = value.strip_suffix(extension) {
            return stripped;
        }
    }
    value
}
