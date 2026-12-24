import type {
  LinkTypeSchema,
  ObjectTypeSchema,
  OntologySchema,
  PropertySchema,
  PropertyValueType,
  SchemaConformanceReport,
  SchemaConformanceViolation,
  SchemaMode,
} from "../../api/types";

export const PROPERTY_VALUE_TYPE_OPTIONS: Array<Exclude<PropertyValueType, { enum: { values: string[] } }>> = [
  "string",
  "integer",
  "float",
  "boolean",
  "timestamp",
  "uri",
];

export const SCHEMA_MODE_OPTIONS: SchemaMode[] = ["advisory", "strict_links"];

export function emptyOntologySchema(): OntologySchema {
  return {
    mode: "advisory",
    object_types: [],
    link_types: [],
  };
}

export function cloneOntologySchema(schema: OntologySchema): OntologySchema {
  return structuredClone(schema);
}

export function schemasAreEqual(left: OntologySchema, right: OntologySchema): boolean {
  return JSON.stringify(normalizeSchemaForCompare(left)) === JSON.stringify(normalizeSchemaForCompare(right));
}

function normalizeSchemaForCompare(schema: OntologySchema): OntologySchema {
  return {
    mode: schema.mode,
    object_types: schema.object_types.map((objectType) => ({
      name: objectType.name,
      description: objectType.description ?? "",
      properties: objectType.properties.map((property) => ({
        key: property.key,
        value_type: property.value_type,
        required: Boolean(property.required),
        allow_multiple: property.allow_multiple !== false,
        description: property.description ?? "",
      })),
    })),
    link_types: schema.link_types.map((link) => ({
      kind: link.kind,
      description: link.description ?? "",
      allowed_sources: [...link.allowed_sources],
      allowed_targets: [...link.allowed_targets],
      allow_self_loop: Boolean(link.allow_self_loop),
      max_per_source: link.max_per_source ?? null,
    })),
  };
}

export function emptyPropertySchema(): PropertySchema {
  return {
    key: "",
    value_type: "string",
    required: false,
    allow_multiple: true,
    description: "",
  };
}

export function emptyObjectTypeSchema(): ObjectTypeSchema {
  return {
    name: "",
    description: "",
    properties: [],
  };
}

export function emptyLinkTypeSchema(): LinkTypeSchema {
  return {
    kind: "",
    description: "",
    allowed_sources: [],
    allowed_targets: [],
    allow_self_loop: false,
    max_per_source: null,
  };
}

export function addObjectType(schema: OntologySchema): OntologySchema {
  return {
    ...schema,
    object_types: [...schema.object_types, emptyObjectTypeSchema()],
  };
}

export function updateObjectType(
  schema: OntologySchema,
  index: number,
  patch: Partial<ObjectTypeSchema>,
): OntologySchema {
  return {
    ...schema,
    object_types: schema.object_types.map((objectType, objectIndex) =>
      objectIndex === index ? { ...objectType, ...patch } : objectType,
    ),
  };
}

export function removeObjectType(schema: OntologySchema, index: number): OntologySchema {
  return {
    ...schema,
    object_types: schema.object_types.filter((_, objectIndex) => objectIndex !== index),
  };
}

export function addPropertyRule(schema: OntologySchema, objectIndex: number): OntologySchema {
  return {
    ...schema,
    object_types: schema.object_types.map((objectType, index) =>
      index === objectIndex
        ? { ...objectType, properties: [...objectType.properties, emptyPropertySchema()] }
        : objectType,
    ),
  };
}

export function updatePropertyRule(
  schema: OntologySchema,
  objectIndex: number,
  propertyIndex: number,
  patch: Partial<PropertySchema>,
): OntologySchema {
  return {
    ...schema,
    object_types: schema.object_types.map((objectType, index) => {
      if (index !== objectIndex) {
        return objectType;
      }
      return {
        ...objectType,
        properties: objectType.properties.map((property, propIndex) =>
          propIndex === propertyIndex ? { ...property, ...patch } : property,
        ),
      };
    }),
  };
}

export function removePropertyRule(
  schema: OntologySchema,
  objectIndex: number,
  propertyIndex: number,
): OntologySchema {
  return {
    ...schema,
    object_types: schema.object_types.map((objectType, index) => {
      if (index !== objectIndex) {
        return objectType;
      }
      return {
        ...objectType,
        properties: objectType.properties.filter((_, propIndex) => propIndex !== propertyIndex),
      };
    }),
  };
}

export function addLinkType(schema: OntologySchema): OntologySchema {
  return {
    ...schema,
    link_types: [...schema.link_types, emptyLinkTypeSchema()],
  };
}

export function updateLinkType(
  schema: OntologySchema,
  index: number,
  patch: Partial<LinkTypeSchema>,
): OntologySchema {
  return {
    ...schema,
    link_types: schema.link_types.map((link, linkIndex) =>
      linkIndex === index ? { ...link, ...patch } : link,
    ),
  };
}

export function removeLinkType(schema: OntologySchema, index: number): OntologySchema {
  return {
    ...schema,
    link_types: schema.link_types.filter((_, linkIndex) => linkIndex !== index),
  };
}

export function parseEndpointList(raw: string): string[] {
  return raw
    .split(/[,\s|]+/)
    .map((value) => value.trim())
    .filter((value) => value.length > 0);
}

export function formatEndpointList(values: string[]): string {
  return values.join(", ");
}

export function isEnumValueType(
  value: PropertyValueType,
): value is { enum: { values: string[] } } {
  return typeof value === "object" && value !== null && "enum" in value;
}

export function valueTypeSelectValue(value: PropertyValueType): string {
  return isEnumValueType(value) ? "enum" : value;
}

export function propertyValueTypeFromSelect(
  selected: string,
  enumValues: string[],
): PropertyValueType {
  if (selected === "enum") {
    return { enum: { values: enumValues.length > 0 ? enumValues : ["value"] } };
  }
  if (
    selected === "string" ||
    selected === "integer" ||
    selected === "float" ||
    selected === "boolean" ||
    selected === "timestamp" ||
    selected === "uri"
  ) {
    return selected;
  }
  return "string";
}

export function parseEnumValues(raw: string): string[] {
  return raw
    .split(",")
    .map((value) => value.trim())
    .filter((value) => value.length > 0);
}

export function formatEnumValues(value: PropertyValueType): string {
  if (!isEnumValueType(value)) {
    return "";
  }
  return value.enum.values.join(", ");
}

export type SchemaJsonParseResult =
  | { ok: true; schema: OntologySchema }
  | { ok: false; error: string };

export function parseSchemaJson(raw: string): SchemaJsonParseResult {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch (error) {
    return {
      ok: false,
      error: error instanceof Error ? error.message : "invalid JSON",
    };
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    return { ok: false, error: "schema JSON must be an object" };
  }
  const record = parsed as Record<string, unknown>;
  const mode = record.mode === "strict_links" ? "strict_links" : "advisory";
  if (!Array.isArray(record.object_types)) {
    return { ok: false, error: "object_types must be an array" };
  }
  if (!Array.isArray(record.link_types)) {
    return { ok: false, error: "link_types must be an array" };
  }
  for (const objectType of record.object_types) {
    if (!objectType || typeof objectType !== "object" || Array.isArray(objectType)) {
      return { ok: false, error: "each object type must be an object" };
    }
    const objectRecord = objectType as Record<string, unknown>;
    if (typeof objectRecord.name !== "string" || objectRecord.name.trim() === "") {
      return { ok: false, error: "object type name must not be empty" };
    }
    if (!Array.isArray(objectRecord.properties)) {
      return { ok: false, error: `object type ${objectRecord.name} properties must be an array` };
    }
  }
  for (const linkType of record.link_types) {
    if (!linkType || typeof linkType !== "object" || Array.isArray(linkType)) {
      return { ok: false, error: "each link type must be an object" };
    }
    const linkRecord = linkType as Record<string, unknown>;
    if (typeof linkRecord.kind !== "string" || linkRecord.kind.trim() === "") {
      return { ok: false, error: "link type kind must not be empty" };
    }
  }
  return {
    ok: true,
    schema: {
      mode,
      object_types: record.object_types as ObjectTypeSchema[],
      link_types: record.link_types as LinkTypeSchema[],
    },
  };
}

export function stringifySchemaJson(schema: OntologySchema): string {
  return `${JSON.stringify(schema, null, 2)}\n`;
}

export function filterViolationsByRule(
  violations: SchemaConformanceViolation[],
  ruleFilter: string | null,
): SchemaConformanceViolation[] {
  if (!ruleFilter) {
    return violations;
  }
  return violations.filter((violation) => violation.rule === ruleFilter);
}

export function byKindEntries(
  report: SchemaConformanceReport | null,
): Array<{ kind: string; count: number }> {
  if (!report) {
    return [];
  }
  return Object.entries(report.by_kind)
    .map(([kind, count]) => ({ kind, count }))
    .sort((left, right) => left.kind.localeCompare(right.kind));
}

export function formatConformancePct(value: number): string {
  if (!Number.isFinite(value)) {
    return "100.0%";
  }
  return `${value.toFixed(1)}%`;
}
