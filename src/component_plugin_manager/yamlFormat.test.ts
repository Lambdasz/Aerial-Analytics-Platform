import { describe, expect, it } from "vitest";
import { formatRawYaml } from "./yamlFormat";

describe("formatRawYaml", () => {
  it("formats nested objects and arrays as multi-line YAML without throwing on undefined", () => {
    const out = formatRawYaml({ metadata: { id: "template-analysis-plugin" }, tags: ["rgb"] });
    expect(out).toContain("metadata:");
    expect(out).toContain("id: template-analysis-plugin");
    expect(out).toContain("- rgb");
    expect(formatRawYaml(undefined)).toBe("");
  });
});
