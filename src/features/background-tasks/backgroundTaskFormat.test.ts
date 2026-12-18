import { describe, expect, it } from "vitest";
import { translateIn, type MessageKey, type MessageVars } from "../../lib/i18n";
import { taskTitle } from "./backgroundTaskFormat";

const tEn = (key: MessageKey, vars?: MessageVars) => translateIn("en", key, vars);
const tId = (key: MessageKey, vars?: MessageVars) => translateIn("id", key, vars);

describe("taskTitle for plugin batches", () => {
  it("translates a batch of several plugins", () => {
    const task = { kind: "plugin_batch" as const, title: "Analisis batch (2 plugin)" };
    expect(taskTitle(task, tEn)).toBe("Batch analysis (2 plugins)");
    expect(taskTitle(task, tId)).toBe("Analisis batch (2 plugin)");
  });

  it("keeps the plugin's own name for a single-plugin run", () => {
    const task = { kind: "plugin_batch" as const, title: "Analisis · RGB Vegetation Detection" };
    expect(taskTitle(task, tEn)).toBe("Analysis · RGB Vegetation Detection");
    expect(taskTitle(task, tId)).toBe("Analisis · RGB Vegetation Detection");
  });

  it("shows an unknown title as sent", () => {
    expect(taskTitle({ kind: "plugin_batch", title: "Something else" }, tEn)).toBe(
      "Something else",
    );
  });
});
