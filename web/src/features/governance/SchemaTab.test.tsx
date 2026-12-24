import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type { OntologySchema, SchemaValidationReport } from "../../api/types";
import { SchemaTab } from "./SchemaTab";

const schema: OntologySchema = {
  mode: "advisory",
  object_types: [
    {
      name: "domain",
      description: "DNS name",
      properties: [
        { key: "registrar", value_type: "string", required: true },
        { key: "status", value_type: { enum: { values: ["active", "hold"] } } },
      ],
    },
  ],
  link_types: [
    {
      kind: "resolves_to",
      allowed_sources: ["domain"],
      allowed_targets: ["ip"],
    },
  ],
};

const report: SchemaValidationReport = {
  entities_checked: 2,
  assertions_checked: 1,
  relationships_checked: 1,
  violation_count: 1,
  by_kind: { missing_required_property: 1 },
  conformant: false,
  violations: [
    {
      kind: "missing_required_property",
      severity: "error",
      subject_id: "e1",
      key: "registrar",
      detail: "domain missing required registrar",
    },
  ],
};

function createClient(overrides: Partial<ApiClient> = {}): ApiClient {
  return {
    getSchema: vi.fn(async () => ({
      schema,
      configured: true,
      updated_at: "2024-01-01T00:00:00Z",
    })),
    validateSchema: vi.fn(async () => report),
    getSchemaConformance: vi.fn(async () => ({
      total_checked: 2,
      compliant_count: 1,
      violation_count: 1,
      conformance_pct: 50,
      by_kind: { missing_required_property: 1 },
      violations: [],
    })),
    saveSchema: vi.fn(async () => ({
      schema,
      configured: true,
      updated_at: "2024-01-01T00:00:00Z",
      conformance: {
        total_checked: 0,
        compliant_count: 0,
        violation_count: 0,
        conformance_pct: 100,
        by_kind: {},
        violations: [],
      },
    })),
    deleteSchema: vi.fn(async () => ({ cleared: true })),
    ...overrides,
  } as unknown as ApiClient;
}

describe("SchemaTab", () => {
  it("renders schema definition and clickable violations", async () => {
    const user = userEvent.setup();
    const onSelectEntity = vi.fn();
    const client = createClient();
    render(
      <SchemaTab
        client={client}
        caseId="c1"
        caseMarking="tlp:amber"
        onSelectEntity={onSelectEntity}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("schema-mode")).toHaveTextContent("advisory");
    });
    expect(screen.getByTestId("object-type-domain")).toHaveTextContent("registrar");
    expect(screen.getByTestId("link-type-resolves_to")).toHaveTextContent("domain");
    expect(screen.getByTestId("schema-conformant")).toHaveTextContent("VIOLATIONS");
    expect(screen.getByTestId("schema-stats")).toHaveTextContent("1 violations");

    await user.click(screen.getByTestId("violation-subject-e1"));
    expect(onSelectEntity).toHaveBeenCalledWith("e1");
    expect(client.validateSchema).toHaveBeenCalledWith("c1", {
      maxMarking: "tlp:amber",
    });
  });

  it("handles missing schema without validate call succeeding", async () => {
    const client = createClient({
      getSchema: vi.fn(async () => ({
        schema: {
          mode: "advisory" as const,
          object_types: [],
          link_types: [],
        },
        configured: false,
        updated_at: null,
      })),
      validateSchema: vi.fn(async () => {
        throw new Error("should not run");
      }),
    });
    render(<SchemaTab client={client} caseId="c1" onSelectEntity={vi.fn()} />);
    await waitFor(() => {
      expect(screen.getByTestId("schema-definition")).toHaveTextContent(
        "No ontology schema configured",
      );
    });
    expect(client.validateSchema).not.toHaveBeenCalled();
  });
});
