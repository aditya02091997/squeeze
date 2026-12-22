import { describe, expect, it } from "vitest";
import { formatBytes, formatDims, formatDuration, formatEta } from "./format";

describe("formatBytes", () => {
  it("rounds MB to whole numbers", () => expect(formatBytes(19_278_497)).toBe("19 MB"));
  it("shows GB with one decimal", () => expect(formatBytes(2_100_000_000)).toBe("2.1 GB"));
  it("shows sub-MB with one decimal", () => expect(formatBytes(950_000)).toBe("0.9 MB"));
  it("does not show 1000 MB", () => expect(formatBytes(999_600_000)).toBe("1.0 GB"));
  it("rounds up to 1 MB rather than 1.0 MB", () => expect(formatBytes(999_990)).toBe("1 MB"));
});

describe("formatBytes in Windows Explorer units", () => {
  it("uses 1024³ bytes per GB", () => expect(formatBytes(6_831_000_000, true)).toBe("6.4 GB"));
  it("uses 1024² bytes per MB", () => expect(formatBytes(20_000_000, true)).toBe("19 MB"));
  it("rounds to GB at the seam", () => expect(formatBytes(1_073_700_000, true)).toBe("1.0 GB"));
  it("explicit decimal stays decimal", () => expect(formatBytes(20_000_000, false)).toBe("20 MB"));
});

describe("durations", () => {
  it("formatEta", () => expect(formatEta(75)).toBe("1:15 left"));
  it("formatDuration floors seconds", () => expect(formatDuration(74.37)).toBe("1:14"));
  it("formatDuration with hours", () => expect(formatDuration(3723)).toBe("1:02:03"));
  it("formatEta short", () => expect(formatEta(4.2)).toBe("0:04 left"));
});

describe("formatDims", () => {
  // Probe already reports display (post-rotation) dimensions: a portrait clip is 2160×3840.
  it("shows width×height as given", () => expect(formatDims(2160, 3840)).toBe("2160×3840"));
});
