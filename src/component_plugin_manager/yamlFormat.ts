import { dump } from "js-yaml";

/** Formats arbitrary contract or payload data as multi-line YAML for raw inspection. */
export function formatRawYaml(data: unknown): string {
  if (data === undefined) return "";
  return dump(data, { noRefs: true, lineWidth: 100, skipInvalid: true });
}
