import { describe, expect, it } from "vitest";

import {
  bankColor,
  bankMonthCell,
  indexBankMonths,
  monthBounds,
  monthInYear,
  monthParts,
  monthsOfYear,
  pivotBankMonths,
  resolveMonth,
  yearsOf,
} from "./months";
import type { BankMonthlyFlow } from "../types/ipc";

const rows: BankMonthlyFlow[] = [
  { month: "2026-01", bank: "Banco Iberia", income: "1850.00", expense: "620.40", net: "1229.60" },
  { month: "2026-02", bank: "Banco Iberia", income: "1850.00", expense: "702.10", net: "1147.90" },
  { month: "2026-02", bank: "Caja Levante", income: "0.00", expense: "310.00", net: "-310.00" },
];

describe("pivotBankMonths", () => {
  it("pone un valor por banco en cada mes y rellena con cero los huecos", () => {
    const points = pivotBankMonths(
      rows,
      ["2026-01", "2026-02"],
      ["Banco Iberia", "Caja Levante"],
      "expense",
    );

    expect(points).toEqual([
      { month: "2026-01", "Banco Iberia": 620.4, "Caja Levante": 0 },
      { month: "2026-02", "Banco Iberia": 702.1, "Caja Levante": 310 },
    ]);
  });

  it("sigue la métrica pedida", () => {
    const [, february] = pivotBankMonths(rows, ["2026-01", "2026-02"], ["Caja Levante"], "net");
    expect(february?.["Caja Levante"]).toBe(-310);
  });
});

describe("índices de celdas", () => {
  it("encuentra la celda banco × mes y no inventa las que faltan", () => {
    const index = indexBankMonths(rows);
    expect(bankMonthCell(index, "2026-02", "Caja Levante")?.expense).toBe("310.00");
    expect(bankMonthCell(index, "2026-01", "Caja Levante")).toBeUndefined();
  });
});

describe("monthBounds", () => {
  it("cubre el mes entero, años bisiestos incluidos", () => {
    expect(monthBounds("2026-02")).toEqual({ from: "2026-02-01", to: "2026-02-28" });
    expect(monthBounds("2028-02")).toEqual({ from: "2028-02-01", to: "2028-02-29" });
    expect(monthBounds("2025-12")).toEqual({ from: "2025-12-01", to: "2025-12-31" });
  });
});

describe("elegir un mes", () => {
  const months = ["2025-07", "2025-11", "2026-01", "2026-07"];

  it("abre por el más reciente y respeta el elegido mientras tenga movimientos", () => {
    expect(resolveMonth(months, null)).toBe("2026-07");
    expect(resolveMonth(months, "2025-11")).toBe("2025-11");
    expect(resolveMonth(months, "2024-03")).toBe("2026-07");
    expect(resolveMonth([], "2025-11")).toBeNull();
  });

  it("al cambiar de año mantiene el mes si lo hay", () => {
    expect(monthInYear(months, "2026-07", "2025")).toBe("2025-07");
    expect(monthInYear(months, "2026-01", "2025")).toBe("2025-11");
    expect(monthInYear(months, "2026-01", "2020")).toBeNull();
  });

  it("nombra los meses y lista los años sin repetir", () => {
    expect(monthParts("2026-07")).toEqual({ name: "julio", year: "2026" });
    expect(monthsOfYear("2026")).toHaveLength(12);
    expect(monthsOfYear("2026")[6]).toBe("2026-07");
    expect(yearsOf(months)).toEqual(["2025", "2026"]);
  });
});

describe("bankColor", () => {
  it("da la vuelta a la paleta en vez de quedarse sin color", () => {
    expect(bankColor(0)).toBe(bankColor(6));
    expect(bankColor(1)).not.toBe(bankColor(0));
  });
});
