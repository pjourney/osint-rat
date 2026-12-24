/** Clickable example chips that match valid OQL grammar in `src/model/oql.rs`. */
export const OQL_EXAMPLES: Array<{ label: string; query: string }> = [
  { label: "Domains", query: "kind = domain LIMIT 25" },
  { label: "IPs", query: "kind = ip ORDER BY degree DESC LIMIT 25" },
  { label: "Collected", query: "provenance = collected LIMIT 50" },
  { label: "TLP ≤ green", query: "marking <= tlp:green LIMIT 50" },
  { label: "Has ASN", query: 'has prop.asn LIMIT 25' },
  { label: "Admiralty", query: "admiralty >= B2 LIMIT 25" },
  { label: "Linked", query: "has rel resolves_to LIMIT 25" },
  { label: "Kind set", query: "kind in (domain, ip, email) LIMIT 40" },
];
