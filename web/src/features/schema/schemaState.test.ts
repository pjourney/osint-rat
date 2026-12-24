import { describe, expect, it } from "vitest";
import type { OntologySchema, SchemaConformanceViolation } from "../../api/types";
import {
  addObjectType,
  addPropertyRule,
  emptyOntologySchema,
  filterViolationsByRule,
  formatConformancePct,
  parseSchemaJson,
  schemasAreEqual,
  stringifySchemaJson,
  updatePropertyRule,
} from "./schemaState";

describe("schemaState", () => {
  it("adds object types and property rules without mutating the original", () => {
    const input: OntologySchema = emptyOntologySchema();
    const withObject = addObjectType(input);
    expect(input.object_types).toHaveLength(0);
    expect(withObject.object_types).toHaveLength(1);
    const withProperty = addPropertyRule(withObject, 0);
    expect(withProperty.object_types[0]?.properties).toHaveLength(1);
    const renamed = updatePropertyRule(withProperty, 0, 0, {
      key: "registrar",
      required: true,
      value_type: "string",
    });
    expect(renamed.object_types[0]?.properties[0]?.key).toBe("registrar");
    expect(renamed.object_types[0]?.properties[0]?.required).toBe(true);
    expect(schemasAreEqual(withProperty, renamed)).toBe(false);
  });

  it("parses and stringifies schema JSON with client-side validation", () => {
    const schema: OntologySchema = {
      mode: "strict_links",
      object_types: [
        {
          name: "domain",
          properties: [{ key: "registrar", value_type: "string", required: true }],
        },
      ],
      link_types: [],
    };
    const text = stringifySchemaJson(schema);
    const parsed = parseSchemaJson(text);
    expect(parsed.ok).toBe(true);
    if (parsed.ok) {
      expect(parsed.schema.mode).toBe("strict_links");
      expect(parsed.schema.object_types[0]?.name).toBe("domain");
    }
    expect(parseSchemaJson("{").ok).toBe(false);
    expect(parseSchemaJson('{"object_types":[{"name":"","properties":[]}]}').ok).toBe(
      false,
    );
  });

  it("filters violations by rule and formats conformance percent", () => {
    const violations: SchemaConformanceViolation[] = [
      {
        entity_id: "e1",
        short_ref: "E-1",
        entity_kind: "domain",
        display_label: "example.com",
        rule: "missing_required_property",
        field: "registrar",
        message: "missing registrar",
      },
      {
        entity_id: "e2",
        short_ref: "E-2",
        entity_kind: "ip",
        display_label: "192.0.2.1",
        rule: "invalid_property_type",
        field: "score",
        message: "not an integer",
      },
    ];
    expect(filterViolationsByRule(violations, null)).toHaveLength(2);
    expect(filterViolationsByRule(violations, "missing_required_property")).toEqual([
      violations[0],
    ]);
    expect(formatConformancePct(100)).toBe("100.0%");
    expect(formatConformancePct(66.7)).toBe("66.7%");
  });
});
