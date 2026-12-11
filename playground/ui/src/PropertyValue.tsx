import type { PropertyKind } from "./api";

/**
 * A property cell. Values arrive as CSV text; booleans ("True", "False") are shown as GQL writes them
 * (`true`, `false`), everything else as is. An empty CSV cell is a dimmed null.
 */
export function PropertyValue({ value, kind }: { value: string | null | undefined; kind?: PropertyKind }) {
  if (value === undefined) return null;
  if (value === null) return <span className="null">null</span>;
  if (kind === "boolean") return <>{value.toLowerCase()}</>;
  return <>{value}</>;
}
