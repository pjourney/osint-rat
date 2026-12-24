/** @deprecated Prefer `features/snapshots`. Playbook orchestration lives in `features/playbooks`. */
export {
  SnapshotDeltaStudio as SnapshotsStudio,
  SnapshotDeltaStudio,
  buildDiffRows,
  filterDiffRows,
  filterSnapshots,
  findPreviousRun,
  metricTotals,
  uniqueCollectors,
  uniqueTargets,
  type DiffRow,
} from "../snapshots";
