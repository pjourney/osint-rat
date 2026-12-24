type Props = {
  grade: string | null | undefined;
};

const GRADE_RE = /^[A-F][1-6]$/i;

export function AdmiraltyBadge({ grade }: Props) {
  if (!grade || !GRADE_RE.test(grade.trim())) {
    return null;
  }
  const normalized = grade.trim().toUpperCase();
  const source = normalized.charAt(0);
  const info = normalized.charAt(1);
  const tone =
    source <= "B" && info <= "2"
      ? { fg: "#3d9b6a", bg: "rgba(35, 133, 81, 0.16)", border: "rgba(35, 133, 81, 0.45)" }
      : source <= "C" && info <= "3"
        ? { fg: "#d4923c", bg: "rgba(200, 118, 25, 0.16)", border: "rgba(200, 118, 25, 0.45)" }
        : { fg: "#cd4246", bg: "rgba(205, 66, 70, 0.14)", border: "rgba(205, 66, 70, 0.4)" };
  return (
    <span
      className="mono inline-flex items-center rounded-[2px] px-1.5 py-[1px] text-[10px] font-semibold tracking-wide"
      style={{
        color: tone.fg,
        background: tone.bg,
        border: `1px solid ${tone.border}`,
      }}
      title={`NATO Admiralty ${normalized}`}
      data-testid="admiralty-badge"
      data-grade={normalized}
    >
      {normalized}
    </span>
  );
}
