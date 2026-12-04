import { describe, expect, it } from "vitest";

import {
  bankColor,
  bankMonthCell,
  categoryMonthCell,
  heatIntensity,
  indexBankMonths,
  indexCategoryMonths,
  monthBounds,
  pivotBankMonths,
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

  it("distingue lo no categorizado de una categoría", () => {
    const index = indexCategoryMonths([
      { month: "2026-01", categoryId: null, name: "Sin categoría", color: "#8a8a8a", total: "12.00", transactions: 1 },
      { month: "2026-01", categoryId: 3, name: "Ocio", color: "#000", total: "40.00", transactions: 2 },
    ]);
    expect(categoryMonthCell(index, "2026-01", null)?.total).toBe("12.00");
    expect(categoryMonthCell(index, "2026-01", 3)?.total).toBe("40.00");
    expect(categoryMonthCell(index, "2026-02", 3)).toBeUndefined();
  });
});

describe("monthBounds", () => {
  it("cubre el mes entero, años bisiestos incluidos", () => {
    expect(monthBounds("2026-02")).toEqual({ from: "2026-02-01", to: "2026-02-28" });
    expect(monthBounds("2028-02")).toEqual({ from: "2028-02-01", to: "2028-02-29" });
    expect(monthBounds("2025-12")).toEqual({ from: "2025-12-01", to: "2025-12-31" });
  });
});

describe("heatIntensity", () => {
  it("se queda entre 0 y 1", () => {
    expect(heatIntensity("50.00", 100)).toBe(0.5);
    expect(heatIntensity("500.00", 100)).toBe(1);
    expect(heatIntensity("0.00", 100)).toBe(0);
    expect(heatIntensity("10.00", 0)).toBe(0);
  });
});

describe("bankColor", () => {
  it("da la vuelta a la paleta en vez de quedarse sin color", () => {
    expect(bankColor(0)).toBe(bankColor(6));
    expect(bankColor(1)).not.toBe(bankColor(0));
  });
});
