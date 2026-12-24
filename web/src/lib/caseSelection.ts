/** Resolve a CLI/UI preferred case token to an investigation UUID. */

export type CaseIdentity = {
  investigation: {
    id: string;
    name: string;
  };
};

export function resolvePreferredCaseId(
  cases: readonly CaseIdentity[],
  preferred: string | null,
): string | null {
  if (cases.length === 0) {
    return null;
  }
  if (!preferred) {
    return cases[0]?.investigation.id ?? null;
  }
  const exactId = cases.find((item) => item.investigation.id === preferred);
  if (exactId) {
    return exactId.investigation.id;
  }
  const exactName = cases.find((item) => item.investigation.name === preferred);
  if (exactName) {
    return exactName.investigation.id;
  }
  const prefixMatches = cases.filter((item) => item.investigation.id.startsWith(preferred));
  if (prefixMatches.length === 1) {
    return prefixMatches[0]?.investigation.id ?? null;
  }
  return cases[0]?.investigation.id ?? null;
}
