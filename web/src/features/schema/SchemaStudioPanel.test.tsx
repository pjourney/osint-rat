import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ApiClient } from "../../api/client";
import type {
  OntologySchema,
  OntologySchemaPage,
  SchemaConformanceReport,
} from "../../api/types";
import { SchemaStudioPanel } from "./SchemaStudioPanel";

const schema: OntologySchema = {
  mode: "advisory",
  object_types: [
    {
      name: "domain",
      description: "DNS name",
      properties: [{ key: "registrar", value_type: "string", required: true }],
    },
  ],
  link_types: [],
};

const report: SchemaConformanceReport = {
  total_checked: 2,
  compliant_count: 1,
  violation_count: 1,
  conformance_pct: 50.0,
  by_kind: { missing_required_property: 1 },
  violations: [
    {
      entity_id: "e1",
      short_ref: "E-1",
      entity_kind: "domain",
      display_label: "example.com",
      rule: "missing_required_property",
      field: "registrar",
      message: "domain missing required registrar",
    },
  ],
};

function createClient(overrides: Partial<ApiClient> = {}): ApiClient {
  const page: OntologySchemaPage = {
    schema,
    configured: true,
    updated_at: "2024-01-01T00:00:00Z",
  };
  return {
    getSchema: vi.fn(async () => page),
    getSchemaConformance: vi.fn(async () => report),
    saveSchema: vi.fn(async (_id: string, next: OntologySchema) => ({
      schema: next,
      configured: true,
      updated_at: "2024-01-02T00:00:00Z",
      conformance: report,
    })),
    deleteSchema: vi.fn(async () => ({ cleared: true })),
    validateSchema: vi.fn(async () => {
      throw new Error("validate unused");
    }),
    ...overrides,
  } as unknown as ApiClient;
}

describe("SchemaStudioPanel", () => {
  it("edits a property rule, saves schema, filters violations, and jumps to entity", async () => {
    const user = userEvent.setup();
    const onSelectEntity = vi.fn();
    const client = createClient();
    render(
      <SchemaStudioPanel
        client={client}
        caseId="c1"
        caseMarking="tlp:amber"
        onSelectEntity={onSelectEntity}
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("schema-conformance-pct")).toHaveTextContent("50.0%");
    });
    expect(screen.getByTestId("schema-object-name-0")).toHaveValue("domain");

    await user.click(screen.getByTestId("schema-add-property-0"));
    const keyInput = screen.getByTestId("schema-property-key-0-1");
    await user.clear(keyInput);
    await user.type(keyInput, "score");
    expect(screen.getByTestId("schema-unsaved")).toBeInTheDocument();

    await user.click(screen.getByTestId("schema-save"));
    await waitFor(() => {
      expect(client.saveSchema).toHaveBeenCalledWith(
        "c1",
        expect.objectContaining({
          object_types: expect.arrayContaining([
            expect.objectContaining({
              properties: expect.arrayContaining([
                expect.objectContaining({ key: "score" }),
              ]),
            }),
          ]),
        }),
      );
    });

    await user.click(screen.getByTestId("schema-filter-missing_required_property"));
    expect(screen.getByTestId("schema-violation-e1-missing_required_property")).toBeInTheDocument();
    await user.click(screen.getByTestId("schema-jump-e1"));
    expect(onSelectEntity).toHaveBeenCalledWith("e1");
    expect(client.getSchemaConformance).toHaveBeenCalledWith("c1", {
      maxMarking: "tlp:amber",
    });
  });

  it("loads an empty default schema without conformance when not configured", async () => {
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
      getSchemaConformance: vi.fn(async () => {
        throw new Error("should not run");
      }),
    });
    render(<SchemaStudioPanel client={client} caseId="c1" onSelectEntity={vi.fn()} />);
    await waitFor(() => {
      expect(screen.getByTestId("schema-configured")).toHaveTextContent("Not configured");
    });
    expect(client.getSchemaConformance).not.toHaveBeenCalled();
    expect(screen.getByTestId("schema-conformance-bar")).toHaveTextContent(
      "Conformance summary appears",
    );
  });
});
