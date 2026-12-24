import { useEffect, useState, type ReactNode } from "react";
import type { ApiClient } from "../../api/client";
import type {
  Confidence,
  Entity,
  Marking,
  Provenance,
} from "../../api/types";
import { ModalShell } from "./ModalShell";

export type AuthoringKind = "case" | "entity" | "relationship" | "finding" | null;

export type RelationshipPrefill = {
  fromId: string;
  toId: string;
  provenance?: Provenance;
};

type Props = {
  client: ApiClient;
  caseId: string | null;
  entities: Entity[];
  kind: AuthoringKind;
  relationshipPrefill?: RelationshipPrefill | null;
  onClose: () => void;
  onCreatedCase: (id: string) => void;
  onRefreshCase: () => void;
};

const MARKINGS: Marking[] = [
  "unmarked",
  "tlp:clear",
  "tlp:green",
  "tlp:amber",
  "tlp:amber+strict",
  "tlp:red",
];

const AUTHORING_PROVENANCE: Provenance[] = ["analyst", "external", "analytical"];
const ENTITY_KINDS = [
  "domain",
  "hostname",
  "ip",
  "email",
  "person",
  "organization",
  "url",
  "username",
];
const CONFIDENCES: Confidence[] = ["unknown", "low", "medium", "high", "confirmed"];

export function AuthoringModals({
  client,
  caseId,
  entities,
  kind,
  relationshipPrefill = null,
  onClose,
  onCreatedCase,
  onRefreshCase,
}: Props) {
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const [caseTitle, setCaseTitle] = useState("");
  const [caseSummary, setCaseSummary] = useState("");
  const [caseMarking, setCaseMarking] = useState<Marking>("tlp:clear");

  const [entityKind, setEntityKind] = useState("domain");
  const [entityValue, setEntityValue] = useState("");
  const [entityLabel, setEntityLabel] = useState("");
  const [entityMarking, setEntityMarking] = useState<Marking>("unmarked");
  const [entityProvenance, setEntityProvenance] = useState<Provenance>("analyst");

  const [fromId, setFromId] = useState("");
  const [toId, setToId] = useState("");
  const [predicate, setPredicate] = useState("related_to");
  const [relConfidence, setRelConfidence] = useState<Confidence>("medium");
  const [relProvenance, setRelProvenance] = useState<Provenance>("analyst");

  const [findingTitle, setFindingTitle] = useState("");
  const [findingBody, setFindingBody] = useState("");
  const [findingProvenance, setFindingProvenance] = useState<Provenance>("analyst");
  const [findingMarking, setFindingMarking] = useState<Marking>("unmarked");

  useEffect(() => {
    if (kind !== "relationship" || !relationshipPrefill) {
      return;
    }
    setFromId(relationshipPrefill.fromId);
    setToId(relationshipPrefill.toId);
    setRelProvenance(relationshipPrefill.provenance ?? "analytical");
    setError(null);
  }, [kind, relationshipPrefill]);

  function resetTransient() {
    setError(null);
    setBusy(false);
  }

  async function submitCase() {
    setBusy(true);
    setError(null);
    try {
      const created = await client.createInvestigation({
        title: caseTitle,
        summary: caseSummary,
        marking: caseMarking,
      });
      onCreatedCase(created.investigation.id);
      resetTransient();
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : "create case failed");
      setBusy(false);
    }
  }

  async function submitEntity() {
    if (!caseId) {
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await client.createEntity(caseId, {
        kind: entityKind,
        canonical_value: entityValue,
        label: entityLabel || undefined,
        marking: entityMarking,
        provenance: entityProvenance,
      });
      onRefreshCase();
      resetTransient();
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : "create entity failed");
      setBusy(false);
    }
  }

  async function submitRelationship() {
    if (!caseId) {
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await client.createRelationship(caseId, {
        from_id: fromId,
        to_id: toId,
        predicate,
        confidence: relConfidence,
        provenance: relProvenance,
      });
      onRefreshCase();
      resetTransient();
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : "create relationship failed");
      setBusy(false);
    }
  }

  async function submitFinding() {
    if (!caseId) {
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await client.createFinding(caseId, {
        title: findingTitle,
        body: findingBody,
        provenance: findingProvenance,
        marking: findingMarking,
      });
      onRefreshCase();
      resetTransient();
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : "create finding failed");
      setBusy(false);
    }
  }

  return (
    <>
      <ModalShell
        open={kind === "case"}
        title="+ New Case"
        onClose={onClose}
        testId="authoring-case-modal"
      >
        <Field label="Title">
          <input
            className="field"
            value={caseTitle}
            onChange={(event) => setCaseTitle(event.target.value)}
            data-testid="case-title"
          />
        </Field>
        <Field label="Summary">
          <textarea
            className="field min-h-20"
            value={caseSummary}
            onChange={(event) => setCaseSummary(event.target.value)}
            data-testid="case-summary"
          />
        </Field>
        <Field label="Marking">
          <select
            className="field"
            value={caseMarking}
            onChange={(event) => setCaseMarking(event.target.value as Marking)}
            data-testid="case-marking"
          >
            {MARKINGS.map((marking) => (
              <option key={marking} value={marking}>
                {marking}
              </option>
            ))}
          </select>
        </Field>
        <FormFooter error={error} busy={busy} onSubmit={() => void submitCase()} />
      </ModalShell>

      <ModalShell
        open={kind === "entity"}
        title="+ Add Entity"
        onClose={onClose}
        testId="authoring-entity-modal"
      >
        <Field label="Kind">
          <select
            className="field"
            value={entityKind}
            onChange={(event) => setEntityKind(event.target.value)}
            data-testid="entity-kind"
          >
            {ENTITY_KINDS.map((item) => (
              <option key={item} value={item}>
                {item}
              </option>
            ))}
          </select>
        </Field>
        <Field label="Canonical value">
          <input
            className="field"
            value={entityValue}
            onChange={(event) => setEntityValue(event.target.value)}
            data-testid="entity-value"
          />
        </Field>
        <Field label="Label">
          <input
            className="field"
            value={entityLabel}
            onChange={(event) => setEntityLabel(event.target.value)}
            data-testid="entity-label"
          />
        </Field>
        <Field label="Marking">
          <select
            className="field"
            value={entityMarking}
            onChange={(event) => setEntityMarking(event.target.value as Marking)}
            data-testid="entity-marking"
          >
            {MARKINGS.map((marking) => (
              <option key={marking} value={marking}>
                {marking}
              </option>
            ))}
          </select>
        </Field>
        <Field label="Provenance">
          <select
            className="field"
            value={entityProvenance}
            onChange={(event) => setEntityProvenance(event.target.value as Provenance)}
            data-testid="entity-provenance"
          >
            {AUTHORING_PROVENANCE.map((item) => (
              <option key={item} value={item}>
                {item}
              </option>
            ))}
          </select>
        </Field>
        <FormFooter error={error} busy={busy} onSubmit={() => void submitEntity()} />
      </ModalShell>

      <ModalShell
        open={kind === "relationship"}
        title="+ Link Relationship"
        onClose={onClose}
        testId="authoring-relationship-modal"
      >
        <Field label="From">
          <select
            className="field"
            value={fromId}
            onChange={(event) => setFromId(event.target.value)}
            data-testid="rel-from"
          >
            <option value="">Select entity</option>
            {entities.map((entity) => (
              <option key={entity.id} value={entity.id}>
                E-{entity.seq} · {entity.label || entity.value}
              </option>
            ))}
          </select>
        </Field>
        <Field label="To">
          <select
            className="field"
            value={toId}
            onChange={(event) => setToId(event.target.value)}
            data-testid="rel-to"
          >
            <option value="">Select entity</option>
            {entities.map((entity) => (
              <option key={entity.id} value={entity.id}>
                E-{entity.seq} · {entity.label || entity.value}
              </option>
            ))}
          </select>
        </Field>
        <Field label="Predicate">
          <input
            className="field"
            value={predicate}
            onChange={(event) => setPredicate(event.target.value)}
            data-testid="rel-predicate"
          />
        </Field>
        <Field label="Confidence">
          <select
            className="field"
            value={relConfidence}
            onChange={(event) => setRelConfidence(event.target.value as Confidence)}
            data-testid="rel-confidence"
          >
            {CONFIDENCES.map((item) => (
              <option key={item} value={item}>
                {item}
              </option>
            ))}
          </select>
        </Field>
        <Field label="Provenance">
          <select
            className="field"
            value={relProvenance}
            onChange={(event) => setRelProvenance(event.target.value as Provenance)}
            data-testid="rel-provenance"
          >
            {AUTHORING_PROVENANCE.map((item) => (
              <option key={item} value={item}>
                {item}
              </option>
            ))}
          </select>
        </Field>
        <FormFooter error={error} busy={busy} onSubmit={() => void submitRelationship()} />
      </ModalShell>

      <ModalShell
        open={kind === "finding"}
        title="+ Add Finding"
        onClose={onClose}
        testId="authoring-finding-modal"
      >
        <Field label="Title">
          <input
            className="field"
            value={findingTitle}
            onChange={(event) => setFindingTitle(event.target.value)}
            data-testid="finding-title"
          />
        </Field>
        <Field label="Body">
          <textarea
            className="field min-h-24"
            value={findingBody}
            onChange={(event) => setFindingBody(event.target.value)}
            data-testid="finding-body"
          />
        </Field>
        <Field label="Provenance">
          <select
            className="field"
            value={findingProvenance}
            onChange={(event) => setFindingProvenance(event.target.value as Provenance)}
            data-testid="finding-provenance"
          >
            {AUTHORING_PROVENANCE.map((item) => (
              <option key={item} value={item}>
                {item}
              </option>
            ))}
          </select>
        </Field>
        <Field label="Marking">
          <select
            className="field"
            value={findingMarking}
            onChange={(event) => setFindingMarking(event.target.value as Marking)}
            data-testid="finding-marking"
          >
            {MARKINGS.map((marking) => (
              <option key={marking} value={marking}>
                {marking}
              </option>
            ))}
          </select>
        </Field>
        <FormFooter error={error} busy={busy} onSubmit={() => void submitFinding()} />
      </ModalShell>
    </>
  );
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="mb-2 block text-[11px]" style={{ color: "var(--text-muted)" }}>
      <span className="mb-1 block uppercase tracking-wider" style={{ color: "var(--text-faint)" }}>
        {label}
      </span>
      {children}
    </label>
  );
}

function FormFooter({
  error,
  busy,
  onSubmit,
}: {
  error: string | null;
  busy: boolean;
  onSubmit: () => void;
}) {
  return (
    <div className="mt-3 flex items-center justify-between gap-2">
      <div className="text-[11px]" style={{ color: "var(--danger)" }} data-testid="authoring-error">
        {error}
      </div>
      <button
        type="button"
        className="rounded-[3px] border px-3 py-1.5 text-[12px]"
        style={{ borderColor: "var(--accent)", color: "var(--accent)" }}
        disabled={busy}
        onClick={onSubmit}
        data-testid="authoring-submit"
      >
        {busy ? "Saving…" : "Save"}
      </button>
    </div>
  );
}
