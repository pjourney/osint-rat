type Props = {
  title: string;
  pr: string;
  summary: string;
};

export function PlaceholderView({ title, pr, summary }: Props) {
  return (
    <div className="flex h-full items-center justify-center p-8 animate-fade-rise" data-testid="placeholder-view">
      <div
        className="max-w-md rounded-[3px] border px-5 py-6 text-center"
        style={{ borderColor: "var(--border)", background: "var(--bg-1)" }}
      >
        <div className="text-[10px] uppercase tracking-[0.16em]" style={{ color: "var(--text-faint)" }}>
          Coming in {pr}
        </div>
        <h1 className="mt-2 text-[18px] font-semibold">{title}</h1>
        <p className="mt-2 text-[12px]" style={{ color: "var(--text-muted)" }}>
          {summary}
        </p>
      </div>
    </div>
  );
}
