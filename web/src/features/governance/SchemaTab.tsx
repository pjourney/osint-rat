import { useCallback, useEffect, useState } from "react";
import type { ApiClient } from "../../api/client";
import type {
  Marking,
  OntologySchema,
  SchemaValidationReport,
  SchemaViolation,
} from "../../api/types";
import { MarkingPill } from "../../components/MarkingPill";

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

function valueTypeLabel(value: OntologySchema["object_types"][number]["properties"][number]["value_type"]): string {
  if (typeof value === "string") {
    return value;
  }
  return `enum[${value.enum.values.join(", ")}]`;
}

function ViolationRow({
  violation,
  onSelectEntity,
}: {
  violation: SchemaViolation;
  onSelectEntity: (entityId: string) => void;
}) {
  return (
    <li
      className="border-b px-4 py-2"
      style={{ borderColor: "var(--border)" }}
      data-testid={`violation-${violation.subject_id}-${violation.kind}`}
    >
      <div className="flex flex-wrap items-center gap-1.5">
        <span
          className="rounded-[2px] px-1.5 py-[1px] text-[10px] uppercase"
          style={{
            background:
              violation.severity === "error"
                ? "rgba(190, 55, 55, 0.18)"
                : "rgba(200, 150, 40, 0.16)",
            color: violation.severity === "error" ? "#e05b5b" : "#c9a03a",
            border: "1px solid var(--border)",
          }}
        >
          {violation.severity}
        </span>
        <span className="mono text-[10px]" style={{ color: "var(--text-muted)" }}>
          {violation.kind}
        </span>
        {violation.key && (
          <span className="mono text-[10px]" style={{ color: "var(--text-faint)" }}>
            key={violation.key}
          </span>
        )}
      </div>
      <div className="mt-1 text-[12px]">{violation.detail}</div>
      <button
        type="button"
        className="mono mt-1 text-[11px]"
        style={{ color: "var(--accent)" }}
        onClick={() => onSelectEntity(violation.subject_id)}
        data-testid={`violation-subject-${violation.subject_id}`}
      >
        {violation.subject_id.slice(0, 8)}… open in inspector
      </button>
    </li>
  );
}

export function SchemaTab({
  client,
  caseId,
  caseMarking = "tlp:clear",
  onSelectEntity,
}: Props) {
  const [schema, setSchema] = useState<OntologySchema | null>(null);
  const [report, setReport] = useState<SchemaValidationReport | null>(null);
  const [ceiling, setCeiling] = useState<Marking>(
    caseMarking === "unmarked" ? "tlp:clear" : caseMarking,
  );
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const reload = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const schemaPage = await client.getSchema(caseId);
      setSchema(schemaPage.configured ? schemaPage.schema : null);
      if (schemaPage.configured) {
        const validation = await client.validateSchema(caseId, {
          maxMarking: ceiling,
        });
        setReport(validation);
      } else {
        setReport(null);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : "schema load failed");
      setReport(null);
    } finally {
      setBusy(false);
    }
  }, [caseId, ceiling, client]);

  useEffect(() => {
    void reload();
  }, [reload]);

  return (
    <div className="flex min-h-0 flex-1 flex-col" data-testid="schema-tab">
      {error && (
        <div
          className="border-b px-4 py-2 text-[12px]"
          style={{ borderColor: "var(--border)", color: "var(--danger)" }}
          data-testid="schema-error"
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
            Ontology Schema Conformance
          </h3>
          <p className="text-[11px]" style={{ color: "var(--text-muted)" }}>
            Validation is an explicit audit — facts are never dropped.
          </p>
        </div>
        <div className="flex items-center gap-2">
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
            className="rounded-[3px] px-2 py-1 text-[11px] font-medium"
            style={{ background: "var(--accent)", color: "#f4f8ff" }}
            onClick={() => void reload()}
            disabled={busy}
            data-testid="schema-revalidate"
          >
            Revalidate
          </button>
        </div>
      </div>
      <div className="grid min-h-0 flex-1 gap-0 lg:grid-cols-2">
        <section
          className="min-h-0 overflow-auto border-b lg:border-b-0 lg:border-r"
          style={{ borderColor: "var(--border)" }}
          data-testid="schema-definition"
        >
          {!schema && (
            <div className="px-4 py-8 text-[12px]" style={{ color: "var(--text-faint)" }}>
              No ontology schema configured for this case.
            </div>
          )}
          {schema && (
            <div className="space-y-4 px-4 py-3">
              <div className="flex items-center gap-2 text-[12px]">
                <span style={{ color: "var(--text-muted)" }}>Mode</span>
                <span
                  className="rounded-[2px] px-1.5 py-[1px] text-[10px] uppercase"
                  style={{
                    background: "var(--bg-2)",
                    border: "1px solid var(--border)",
                  }}
                  data-testid="schema-mode"
                >
                  {schema.mode}
                </span>
              </div>
              <div>
                <h4 className="text-[11px] font-semibold uppercase tracking-wider">
                  Object types
                </h4>
                <ul className="mt-2 space-y-2">
                  {schema.object_types.map((objectType) => (
                    <li
                      key={objectType.name}
                      className="rounded-[3px] border px-3 py-2"
                      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                      data-testid={`object-type-${objectType.name}`}
                    >
                      <div className="text-[13px] font-medium">{objectType.name}</div>
                      {objectType.description && (
                        <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                          {objectType.description}
                        </div>
                      )}
                      <ul className="mt-2 space-y-1">
                        {objectType.properties.map((property) => (
                          <li
                            key={property.key}
                            className="mono flex flex-wrap items-center gap-2 text-[11px]"
                          >
                            <span>{property.key}</span>
                            <span style={{ color: "var(--text-faint)" }}>
                              {valueTypeLabel(property.value_type)}
                            </span>
                            {property.required && (
                              <span style={{ color: "var(--warn)" }}>required</span>
                            )}
                          </li>
                        ))}
                      </ul>
                    </li>
                  ))}
                </ul>
              </div>
              <div>
                <h4 className="text-[11px] font-semibold uppercase tracking-wider">
                  Link types
                </h4>
                <ul className="mt-2 space-y-2">
                  {schema.link_types.map((link) => (
                    <li
                      key={link.kind}
                      className="rounded-[3px] border px-3 py-2 text-[12px]"
                      style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
                      data-testid={`link-type-${link.kind}`}
                    >
                      <div className="font-medium">{link.kind}</div>
                      <div className="mono mt-1 text-[11px]" style={{ color: "var(--text-muted)" }}>
                        {link.allowed_sources.join(" | ") || "*"} →{" "}
                        {link.allowed_targets.join(" | ") || "*"}
                      </div>
                    </li>
                  ))}
                </ul>
              </div>
            </div>
          )}
        </section>
        <section className="flex min-h-0 flex-col" data-testid="schema-report">
          <div
            className="border-b px-4 py-2"
            style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
          >
            <h4 className="text-[11px] font-semibold uppercase tracking-wider">
              Conformance report
            </h4>
            {report && (
              <div className="mt-2 flex flex-wrap gap-3 text-[11px]" data-testid="schema-stats">
                <span
                  style={{ color: report.conformant ? "var(--ok)" : "var(--danger)" }}
                  data-testid="schema-conformant"
                >
                  {report.conformant ? "CONFORMANT" : "VIOLATIONS"}
                </span>
                <span>{report.violation_count} violations</span>
                <span>{report.entities_checked} entities</span>
                <span>{report.assertions_checked} assertions</span>
                <span>{report.relationships_checked} relationships</span>
              </div>
            )}
            {report && Object.keys(report.by_kind).length > 0 && (
              <div className="mt-2 flex flex-wrap gap-1">
                {Object.entries(report.by_kind).map(([kind, count]) => (
                  <span
                    key={kind}
                    className="mono rounded-[2px] px-1.5 py-[1px] text-[10px]"
                    style={{
                      background: "var(--bg-2)",
                      border: "1px solid var(--border)",
                    }}
                  >
                    {kind}:{count}
                  </span>
                ))}
              </div>
            )}
          </div>
          <ul className="min-h-0 flex-1 overflow-auto">
            {!report && schema === null && (
              <li className="px-4 py-6 text-[12px]" style={{ color: "var(--text-faint)" }}>
                Configure a schema to run conformance.
              </li>
            )}
            {report && report.violations.length === 0 && (
              <li className="px-4 py-6 text-[12px]" style={{ color: "var(--ok)" }}>
                No violations under this marking ceiling.
              </li>
            )}
            {report?.violations.map((violation) => (
              <ViolationRow
                key={`${violation.subject_id}:${violation.kind}:${violation.key ?? ""}:${violation.detail}`}
                violation={violation}
                onSelectEntity={onSelectEntity}
              />
            ))}
          </ul>
        </section>
      </div>
    </div>
  );
}
