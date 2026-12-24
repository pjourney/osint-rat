import { useCallback, useEffect, useMemo, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  Marking,
  OntologySchema,
  SchemaConformanceReport,
  SchemaMode,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";
import {
  addLinkType,
  addObjectType,
  addPropertyRule,
  byKindEntries,
  cloneOntologySchema,
  emptyOntologySchema,
  filterViolationsByRule,
  formatConformancePct,
  formatEndpointList,
  formatEnumValues,
  parseEndpointList,
  parseEnumValues,
  parseSchemaJson,
  propertyValueTypeFromSelect,
  removeLinkType,
  removeObjectType,
  removePropertyRule,
  SCHEMA_MODE_OPTIONS,
  schemasAreEqual,
  stringifySchemaJson,
  updateLinkType,
  updateObjectType,
  updatePropertyRule,
  valueTypeSelectValue,
  PROPERTY_VALUE_TYPE_OPTIONS,
} from "./schemaState";

type Props = {
  client: ApiClient;
  caseId: string;
  caseMarking?: Marking;
  onSelectEntity: (entityId: string) => void;
};

const MARKING_OPTIONS: Marking[] = [
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

type EditorMode = "visual" | "json";

export function SchemaStudioPanel({
  client,
  caseId,
  caseMarking = "tlp:clear",
  onSelectEntity,
}: Props) {
  const [draft, setDraft] = useState<OntologySchema>(emptyOntologySchema);
  const [saved, setSaved] = useState<OntologySchema>(emptyOntologySchema);
  const [configured, setConfigured] = useState(false);
  const [report, setReport] = useState<SchemaConformanceReport | null>(null);
  const [ceiling, setCeiling] = useState<Marking>(
    caseMarking === "unmarked" ? "tlp:clear" : caseMarking,
  );
  const [editorMode, setEditorMode] = useState<EditorMode>("visual");
  const [jsonDraft, setJsonDraft] = useState("");
  const [jsonError, setJsonError] = useState<string | null>(null);
  const [ruleFilter, setRuleFilter] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const hasUnsavedChanges = useMemo(
    () => !schemasAreEqual(draft, saved),
    [draft, saved],
  );

  const filteredViolations = useMemo(
    () => filterViolationsByRule(report?.violations ?? [], ruleFilter),
    [report, ruleFilter],
  );

  const applyLoadedSchema = useCallback((schema: OntologySchema, isConfigured: boolean) => {
    const next = cloneOntologySchema(schema);
    setDraft(next);
    setSaved(cloneOntologySchema(schema));
    setConfigured(isConfigured);
    setJsonDraft(stringifySchemaJson(next));
    setJsonError(null);
  }, []);

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const page = await client.getSchema(caseId);
      applyLoadedSchema(page.schema, page.configured);
      if (page.configured) {
        const conformance = await client.getSchemaConformance(caseId, {
          maxMarking: ceiling,
        });
        setReport(conformance);
      } else {
        setReport(null);
        setRuleFilter(null);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : "schema load failed");
      setReport(null);
    } finally {
      setBusy(false);
    }
  }, [applyLoadedSchema, caseId, ceiling, client]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const syncJsonFromDraft = useCallback((schema: OntologySchema) => {
    setJsonDraft(stringifySchemaJson(schema));
    setJsonError(null);
  }, []);

  const applyJsonToDraft = useCallback(() => {
    const parsed = parseSchemaJson(jsonDraft);
    if (!parsed.ok) {
      setJsonError(parsed.error);
      return false;
    }
    setDraft(parsed.schema);
    setJsonError(null);
    return true;
  }, [jsonDraft]);

  const onSave = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      let schemaToSave = draft;
      if (editorMode === "json") {
        const parsed = parseSchemaJson(jsonDraft);
        if (!parsed.ok) {
          setJsonError(parsed.error);
          setBusy(false);
          return;
        }
        schemaToSave = parsed.schema;
        setDraft(parsed.schema);
      }
      const result = await client.saveSchema(caseId, schemaToSave);
      applyLoadedSchema(result.schema, result.configured);
      setReport(result.conformance);
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to save schema");
    } finally {
      setBusy(false);
    }
  }, [applyLoadedSchema, caseId, client, draft, editorMode, jsonDraft]);

  const onReset = useCallback(() => {
    const next = cloneOntologySchema(saved);
    setDraft(next);
    syncJsonFromDraft(next);
    setError(null);
  }, [saved, syncJsonFromDraft]);

  const onClear = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      await client.deleteSchema(caseId);
      applyLoadedSchema(emptyOntologySchema(), false);
      setReport(null);
      setRuleFilter(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed to clear schema");
    } finally {
      setBusy(false);
    }
  }, [applyLoadedSchema, caseId, client]);

  return (
    <div className="flex min-h-0 flex-1 flex-col" data-testid="schema-studio">
      {error && (
        <div
          className="border-b px-4 py-2 text-[12px]"
          style={{ borderColor: "var(--border)", color: "var(--danger)" }}
          data-testid="schema-studio-error"
          role="alert"
        >
          {error}
        </div>
      )}
      <div
        className="flex flex-wrap items-center justify-between gap-2 border-b px-4 py-2"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <div>
          <h3 className="text-[12px] font-semibold uppercase tracking-wider">
            Schema & Conformance Studio
          </h3>
          <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
            Edit the per-case ontology schema and audit live conformance without dropping facts.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {hasUnsavedChanges && (
            <span
              className="rounded-[2px] px-1.5 py-[1px] text-[10px] uppercase"
              style={{
                background: "rgba(200, 150, 40, 0.16)",
                color: "#c9a03a",
                border: "1px solid var(--border)",
              }}
              data-testid="schema-unsaved"
            >
              Unsaved changes
            </span>
          )}
          <span
            className="rounded-[2px] px-1.5 py-[1px] text-[10px] uppercase"
            style={{
              background: "var(--bg-2)",
              border: "1px solid var(--border)",
              color: "var(--text-muted)",
            }}
            data-testid="schema-configured"
          >
            {configured ? "Configured" : "Not configured"}
          </span>
          <select
            className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)" }}
            value={ceiling}
            onChange={(event) => setCeiling(event.target.value as Marking)}
            data-testid="schema-ceiling"
          >
            {MARKING_OPTIONS.map((marking) => (
              <option key={marking} value={marking}>
                {marking.toUpperCase()}
              </option>
            ))}
          </select>
          <MarkingPill marking={ceiling} />
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
            onClick={() => void reload()}
            disabled={busy}
            data-testid="schema-reload"
          >
            Reload
          </button>
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
            onClick={onReset}
            disabled={busy || !hasUnsavedChanges}
            data-testid="schema-reset"
          >
            Reset
          </button>
          <button
            type="button"
            className="rounded-[3px] border px-2 py-1 text-[11px]"
            style={{ borderColor: "var(--border)", color: "var(--danger)" }}
            onClick={() => void onClear()}
            disabled={busy || (!configured && !hasUnsavedChanges)}
            data-testid="schema-clear"
          >
            Clear
          </button>
          <button
            type="button"
            className="rounded-[3px] px-2 py-1 text-[11px] font-medium"
            style={{ background: "var(--accent)", color: "#f4f8ff" }}
            onClick={() => void onSave()}
            disabled={busy}
            data-testid="schema-save"
          >
            Save schema
          </button>
        </div>
      </div>

      <ConformanceSummaryBar
        report={report}
        ruleFilter={ruleFilter}
        onFilterRule={setRuleFilter}
      />

      <div className="grid min-h-0 flex-1 gap-0 lg:grid-cols-2">
        <section
          className="flex min-h-0 flex-col border-b lg:border-b-0 lg:border-r"
          style={{ borderColor: "var(--border)" }}
          data-testid="schema-editor"
        >
          <div
            className="flex items-center justify-between gap-2 border-b px-4 py-2"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          >
            <h4 className="text-[11px] font-semibold uppercase tracking-wider">
              Visual schema editor
            </h4>
            <div className="flex gap-1">
              <button
                type="button"
                className="rounded-[3px] px-2 py-1 text-[11px]"
                style={{
                  background: editorMode === "visual" ? "var(--accent-soft)" : "transparent",
                  color: editorMode === "visual" ? "var(--text)" : "var(--text-muted)",
                }}
                onClick={() => {
                  if (editorMode === "json") {
                    applyJsonToDraft();
                  }
                  setEditorMode("visual");
                }}
                data-testid="schema-mode-visual"
              >
                Visual
              </button>
              <button
                type="button"
                className="rounded-[3px] px-2 py-1 text-[11px]"
                style={{
                  background: editorMode === "json" ? "var(--accent-soft)" : "transparent",
                  color: editorMode === "json" ? "var(--text)" : "var(--text-muted)",
                }}
                onClick={() => {
                  syncJsonFromDraft(draft);
                  setEditorMode("json");
                }}
                data-testid="schema-mode-json"
              >
                JSON
              </button>
            </div>
          </div>
          {editorMode === "json" ? (
            <div className="flex min-h-0 flex-1 flex-col px-4 py-3">
              {jsonError && (
                <div
                  className="mb-2 text-[12px]"
                  style={{ color: "var(--danger)" }}
                  data-testid="schema-json-error"
                >
                  {jsonError}
                </div>
              )}
              <textarea
                className="mono min-h-[280px] flex-1 rounded-[3px] border bg-transparent p-3 text-[12px]"
                style={{ borderColor: "var(--border)", color: "var(--text)" }}
                value={jsonDraft}
                onChange={(event) => {
                  setJsonDraft(event.target.value);
                  setJsonError(null);
                }}
                spellCheck={false}
                data-testid="schema-json-editor"
              />
              <button
                type="button"
                className="mt-2 self-start rounded-[3px] border px-2 py-1 text-[11px]"
                style={{ borderColor: "var(--border)" }}
                onClick={() => {
                  applyJsonToDraft();
                }}
                data-testid="schema-json-apply"
              >
                Apply JSON to visual draft
              </button>
            </div>
          ) : (
            <div className="min-h-0 flex-1 space-y-4 overflow-auto px-4 py-3">
              <label className="flex items-center gap-2 text-[12px]">
                <span style={{ color: "var(--text-muted)" }}>Mode</span>
                <select
                  className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
                  style={{ borderColor: "var(--border)" }}
                  value={draft.mode}
                  onChange={(event) => {
                    const mode = event.target.value as SchemaMode;
                    const next = { ...draft, mode };
                    setDraft(next);
                    syncJsonFromDraft(next);
                  }}
                  data-testid="schema-mode-select"
                >
                  {SCHEMA_MODE_OPTIONS.map((mode) => (
                    <option key={mode} value={mode}>
                      {mode}
                    </option>
                  ))}
                </select>
              </label>

              <div>
                <div className="mb-2 flex items-center justify-between">
                  <h4 className="text-[11px] font-semibold uppercase tracking-wider">
                    Object types
                  </h4>
                  <button
                    type="button"
                    className="rounded-[3px] border px-2 py-1 text-[11px]"
                    style={{ borderColor: "var(--border)" }}
                    onClick={() => {
                      const next = addObjectType(draft);
                      setDraft(next);
                      syncJsonFromDraft(next);
                    }}
                    data-testid="schema-add-object"
                  >
                    Add object type
                  </button>
                </div>
                <div className="space-y-3">
                  {draft.object_types.map((objectType, objectIndex) => (
                    <div
                      key={`object-${objectIndex}`}
                      className="rounded-[3px] border px-3 py-2"
                      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                      data-testid={`schema-object-${objectIndex}`}
                    >
                      <div className="flex flex-wrap gap-2">
                        <input
                          className="min-w-[140px] flex-1 rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                          style={{ borderColor: "var(--border)" }}
                          value={objectType.name}
                          placeholder="object type name"
                          onChange={(event) => {
                            const next = updateObjectType(draft, objectIndex, {
                              name: event.target.value,
                            });
                            setDraft(next);
                            syncJsonFromDraft(next);
                          }}
                          data-testid={`schema-object-name-${objectIndex}`}
                        />
                        <input
                          className="min-w-[160px] flex-[2] rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                          style={{ borderColor: "var(--border)" }}
                          value={objectType.description ?? ""}
                          placeholder="description"
                          onChange={(event) => {
                            const next = updateObjectType(draft, objectIndex, {
                              description: event.target.value,
                            });
                            setDraft(next);
                            syncJsonFromDraft(next);
                          }}
                        />
                        <button
                          type="button"
                          className="text-[11px]"
                          style={{ color: "var(--danger)" }}
                          onClick={() => {
                            const next = removeObjectType(draft, objectIndex);
                            setDraft(next);
                            syncJsonFromDraft(next);
                          }}
                          data-testid={`schema-remove-object-${objectIndex}`}
                        >
                          Remove
                        </button>
                      </div>
                      <div className="mt-2 space-y-2">
                        {objectType.properties.map((property, propertyIndex) => (
                          <div
                            key={`prop-${objectIndex}-${propertyIndex}`}
                            className="grid gap-2 border-t pt-2 md:grid-cols-[1fr_1fr_auto]"
                            style={{ borderColor: "var(--border)" }}
                            data-testid={`schema-property-${objectIndex}-${propertyIndex}`}
                          >
                            <input
                              className="rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                              style={{ borderColor: "var(--border)" }}
                              value={property.key}
                              placeholder="property key"
                              onChange={(event) => {
                                const next = updatePropertyRule(
                                  draft,
                                  objectIndex,
                                  propertyIndex,
                                  { key: event.target.value },
                                );
                                setDraft(next);
                                syncJsonFromDraft(next);
                              }}
                              data-testid={`schema-property-key-${objectIndex}-${propertyIndex}`}
                            />
                            <select
                              className="rounded-[3px] border bg-transparent px-2 py-1 text-[11px]"
                              style={{ borderColor: "var(--border)" }}
                              value={valueTypeSelectValue(property.value_type)}
                              onChange={(event) => {
                                const next = updatePropertyRule(
                                  draft,
                                  objectIndex,
                                  propertyIndex,
                                  {
                                    value_type: propertyValueTypeFromSelect(
                                      event.target.value,
                                      parseEnumValues(formatEnumValues(property.value_type)),
                                    ),
                                  },
                                );
                                setDraft(next);
                                syncJsonFromDraft(next);
                              }}
                              data-testid={`schema-property-type-${objectIndex}-${propertyIndex}`}
                            >
                              {PROPERTY_VALUE_TYPE_OPTIONS.map((option) => (
                                <option key={option} value={option}>
                                  {option}
                                </option>
                              ))}
                              <option value="enum">enum</option>
                            </select>
                            <div className="flex items-center gap-2">
                              <label className="flex items-center gap-1 text-[11px]">
                                <input
                                  type="checkbox"
                                  checked={Boolean(property.required)}
                                  onChange={(event) => {
                                    const next = updatePropertyRule(
                                      draft,
                                      objectIndex,
                                      propertyIndex,
                                      { required: event.target.checked },
                                    );
                                    setDraft(next);
                                    syncJsonFromDraft(next);
                                  }}
                                  data-testid={`schema-property-required-${objectIndex}-${propertyIndex}`}
                                />
                                required
                              </label>
                              <button
                                type="button"
                                className="text-[11px]"
                                style={{ color: "var(--danger)" }}
                                onClick={() => {
                                  const next = removePropertyRule(
                                    draft,
                                    objectIndex,
                                    propertyIndex,
                                  );
                                  setDraft(next);
                                  syncJsonFromDraft(next);
                                }}
                              >
                                Remove
                              </button>
                            </div>
                            {valueTypeSelectValue(property.value_type) === "enum" && (
                              <input
                                className="md:col-span-3 rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                                style={{ borderColor: "var(--border)" }}
                                value={formatEnumValues(property.value_type)}
                                placeholder="enum values (comma-separated)"
                                onChange={(event) => {
                                  const next = updatePropertyRule(
                                    draft,
                                    objectIndex,
                                    propertyIndex,
                                    {
                                      value_type: {
                                        enum: { values: parseEnumValues(event.target.value) },
                                      },
                                    },
                                  );
                                  setDraft(next);
                                  syncJsonFromDraft(next);
                                }}
                                data-testid={`schema-property-enum-${objectIndex}-${propertyIndex}`}
                              />
                            )}
                            <input
                              className="md:col-span-3 rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                              style={{ borderColor: "var(--border)" }}
                              value={property.description ?? ""}
                              placeholder="description"
                              onChange={(event) => {
                                const next = updatePropertyRule(
                                  draft,
                                  objectIndex,
                                  propertyIndex,
                                  { description: event.target.value },
                                );
                                setDraft(next);
                                syncJsonFromDraft(next);
                              }}
                            />
                          </div>
                        ))}
                        <button
                          type="button"
                          className="rounded-[3px] border px-2 py-1 text-[11px]"
                          style={{ borderColor: "var(--border)" }}
                          onClick={() => {
                            const next = addPropertyRule(draft, objectIndex);
                            setDraft(next);
                            syncJsonFromDraft(next);
                          }}
                          data-testid={`schema-add-property-${objectIndex}`}
                        >
                          Add property
                        </button>
                      </div>
                    </div>
                  ))}
                </div>
              </div>

              <div>
                <div className="mb-2 flex items-center justify-between">
                  <h4 className="text-[11px] font-semibold uppercase tracking-wider">
                    Link types
                  </h4>
                  <button
                    type="button"
                    className="rounded-[3px] border px-2 py-1 text-[11px]"
                    style={{ borderColor: "var(--border)" }}
                    onClick={() => {
                      const next = addLinkType(draft);
                      setDraft(next);
                      syncJsonFromDraft(next);
                    }}
                    data-testid="schema-add-link"
                  >
                    Add link type
                  </button>
                </div>
                <div className="space-y-3">
                  {draft.link_types.map((link, linkIndex) => (
                    <div
                      key={`link-${linkIndex}`}
                      className="rounded-[3px] border px-3 py-2"
                      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                      data-testid={`schema-link-${linkIndex}`}
                    >
                      <div className="flex flex-wrap gap-2">
                        <input
                          className="min-w-[140px] flex-1 rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                          style={{ borderColor: "var(--border)" }}
                          value={link.kind}
                          placeholder="link kind"
                          onChange={(event) => {
                            const next = updateLinkType(draft, linkIndex, {
                              kind: event.target.value,
                            });
                            setDraft(next);
                            syncJsonFromDraft(next);
                          }}
                          data-testid={`schema-link-kind-${linkIndex}`}
                        />
                        <button
                          type="button"
                          className="text-[11px]"
                          style={{ color: "var(--danger)" }}
                          onClick={() => {
                            const next = removeLinkType(draft, linkIndex);
                            setDraft(next);
                            syncJsonFromDraft(next);
                          }}
                        >
                          Remove
                        </button>
                      </div>
                      <div className="mt-2 grid gap-2 md:grid-cols-2">
                        <input
                          className="rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                          style={{ borderColor: "var(--border)" }}
                          value={formatEndpointList(link.allowed_sources)}
                          placeholder="allowed sources (comma-separated)"
                          onChange={(event) => {
                            const next = updateLinkType(draft, linkIndex, {
                              allowed_sources: parseEndpointList(event.target.value),
                            });
                            setDraft(next);
                            syncJsonFromDraft(next);
                          }}
                        />
                        <input
                          className="rounded-[3px] border bg-transparent px-2 py-1 text-[12px]"
                          style={{ borderColor: "var(--border)" }}
                          value={formatEndpointList(link.allowed_targets)}
                          placeholder="allowed targets (comma-separated)"
                          onChange={(event) => {
                            const next = updateLinkType(draft, linkIndex, {
                              allowed_targets: parseEndpointList(event.target.value),
                            });
                            setDraft(next);
                            syncJsonFromDraft(next);
                          }}
                        />
                      </div>
                      <label className="mt-2 flex items-center gap-1 text-[11px]">
                        <input
                          type="checkbox"
                          checked={Boolean(link.allow_self_loop)}
                          onChange={(event) => {
                            const next = updateLinkType(draft, linkIndex, {
                              allow_self_loop: event.target.checked,
                            });
                            setDraft(next);
                            syncJsonFromDraft(next);
                          }}
                        />
                        allow self-loop
                      </label>
                    </div>
                  ))}
                </div>
              </div>
            </div>
          )}
        </section>

        <section className="flex min-h-0 flex-col" data-testid="schema-violations">
          <div
            className="border-b px-4 py-2"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          >
            <h4 className="text-[11px] font-semibold uppercase tracking-wider">
              Violations drill-down
            </h4>
            <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
              Jump straight to the entity inspector for any subject.
            </p>
          </div>
          <ul className="min-h-0 flex-1 overflow-auto">
            {!report && (
              <li className="px-4 py-6 text-[12px]" style={{ color: "var(--text-faint)" }}>
                Save or load a schema to compute live conformance.
              </li>
            )}
            {report && filteredViolations.length === 0 && (
              <li className="px-4 py-6 text-[12px]" style={{ color: "var(--ok)" }}>
                No violations under this marking ceiling
                {ruleFilter ? ` for rule ${ruleFilter}` : ""}.
              </li>
            )}
            {filteredViolations.map((violation) => (
              <li
                key={`${violation.entity_id}:${violation.rule}:${violation.field ?? ""}:${violation.message}`}
                className="border-b px-4 py-2"
                style={{ borderColor: "var(--border)" }}
                data-testid={`schema-violation-${violation.entity_id}-${violation.rule}`}
              >
                <div className="flex flex-wrap items-center gap-1.5">
                  <span
                    className="mono rounded-[2px] px-1.5 py-[1px] text-[10px]"
                    style={{
                      background: "var(--bg-2)",
                      border: "1px solid var(--border)",
                    }}
                  >
                    {violation.short_ref || "—"}
                  </span>
                  <span
                    className="rounded-[2px] px-1.5 py-[1px] text-[10px] uppercase"
                    style={{
                      background: "rgba(70, 110, 180, 0.18)",
                      border: "1px solid var(--border)",
                      color: "var(--accent)",
                    }}
                  >
                    {violation.entity_kind || "unknown"}
                  </span>
                  <span className="text-[12px] font-medium">{violation.display_label || "—"}</span>
                </div>
                <div className="mono mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
                  {violation.rule}
                  {violation.field ? ` · ${violation.field}` : ""}
                </div>
                <div className="mt-1 text-[12px]">{violation.message}</div>
                <button
                  type="button"
                  className="mono mt-1 text-[11px]"
                  style={{ color: "var(--accent)" }}
                  onClick={() => onSelectEntity(violation.entity_id)}
                  data-testid={`schema-jump-${violation.entity_id}`}
                >
                  Jump to entity
                </button>
              </li>
            ))}
          </ul>
        </section>
      </div>
    </div>
  );
}

function ConformanceSummaryBar({
  report,
  ruleFilter,
  onFilterRule,
}: {
  report: SchemaConformanceReport | null;
  ruleFilter: string | null;
  onFilterRule: (rule: string | null) => void;
}) {
  const chips = byKindEntries(report);
  return (
    <div
      className="border-b px-4 py-2"
      style={{ borderColor: "var(--border)", background: "var(--bg-0)" }}
      data-testid="schema-conformance-bar"
    >
      {!report && (
        <div className="text-[11px]" style={{ color: "var(--text-faint)" }}>
          Conformance summary appears after a schema is configured.
        </div>
      )}
      {report && (
        <div className="flex flex-wrap items-center gap-3 text-[11px]">
          <span
            className="text-[13px] font-semibold"
            style={{
              color: report.violation_count === 0 ? "var(--ok)" : "var(--danger)",
            }}
            data-testid="schema-conformance-pct"
          >
            {formatConformancePct(report.conformance_pct)} conforming
          </span>
          <span data-testid="schema-compliant-count">
            {report.compliant_count} compliant
          </span>
          <span data-testid="schema-violation-count">
            {report.violation_count} violations
          </span>
          <span style={{ color: "var(--text-muted)" }}>
            {report.total_checked} checked
          </span>
          <div className="flex flex-wrap gap-1">
            <button
              type="button"
              className="rounded-[2px] px-1.5 py-[1px] text-[10px]"
              style={{
                background: ruleFilter === null ? "var(--accent-soft)" : "var(--bg-2)",
                border: "1px solid var(--border)",
              }}
              onClick={() => onFilterRule(null)}
              data-testid="schema-filter-all"
            >
              all
            </button>
            {chips.map((chip) => (
              <button
                key={chip.kind}
                type="button"
                className="mono rounded-[2px] px-1.5 py-[1px] text-[10px]"
                style={{
                  background:
                    ruleFilter === chip.kind ? "var(--accent-soft)" : "var(--bg-2)",
                  border: "1px solid var(--border)",
                }}
                onClick={() =>
                  onFilterRule(ruleFilter === chip.kind ? null : chip.kind)
                }
                data-testid={`schema-filter-${chip.kind}`}
              >
                {chip.kind}:{chip.count}
              </button>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
