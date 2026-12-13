import { describe, expect, it } from "vitest";
import { sanitizeFileName } from "./fieldValidation";

describe("sanitizeFileName", () => {
  it("keeps a plain image name", () => {
    expect(sanitizeFileName("DJI_0001.JPG")).toBe("DJI_0001.JPG");
  });

  it("drops the directory part of a path", () => {
    expect(sanitizeFileName("/home/user/photos/DJI_0002.JPG")).toBe("DJI_0002.JPG");
    expect(sanitizeFileName("C:\\photos\\DJI_0003.JPG")).toBe("DJI_0003.JPG");
  });

  it("removes HTML metacharacters and control characters", () => {
    expect(sanitizeFileName('x" onerror="alert(1).png')).toBe("x onerror=alert(1).png");
    expect(sanitizeFileName("bad\u0000name.png")).toBe("badname.png");
  });

  it("returns null for an empty name", () => {
    expect(sanitizeFileName("   ")).toBeNull();
    expect(sanitizeFileName(null)).toBeNull();
  });
});
