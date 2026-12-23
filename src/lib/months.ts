import { toChartValue } from "./money";
import type { BankMonthlyFlow } from "../types/ipc";

/**
 * Meses de la vista «Mes a mes» y del gráfico de bancos. Aquí no se suma
 * dinero: el núcleo ya lo devuelve calculado y esto solo lo coloca.
 */

/** Qué lado del flujo se dibuja. */
export type FlowMetric = "expense" | "income" | "net";

const SERIES_COLORS = [
  "var(--series-1)",
  "var(--series-2)",
  "var(--series-3)",
  "var(--series-4)",
  "var(--series-5)",
  "var(--series-6)",
];

/**
 * Color fijo de cada banco según su posición en la lista ordenada por nombre,
 * para que un banco no cambie de color al cambiar de periodo o de métrica.
 */
export function bankColor(index: number): string {
  return SERIES_COLORS[index % SERIES_COLORS.length] ?? SERIES_COLORS[0]!;
}

/** Clave estable de una celda banco × mes. */
function cellKey(month: string, bank: string): string {
  return `${month}\u0000${bank}`;
}

/** Índice de las celdas banco × mes para buscarlas al pintar la rejilla. */
export function indexBankMonths(rows: BankMonthlyFlow[]): Map<string, BankMonthlyFlow> {
  return new Map(rows.map((row) => [cellKey(row.month, row.bank), row]));
}

export function bankMonthCell(
  index: Map<string, BankMonthlyFlow>,
  month: string,
  bank: string,
): BankMonthlyFlow | undefined {
  return index.get(cellKey(month, bank));
}

/** Punto del gráfico apilado: un mes con un valor por banco. */
export interface BankChartPoint {
  month: string;
  [bank: string]: number | string;
}

/**
 * Pivota las filas banco × mes a un punto por mes, que es lo que pide Recharts
 * para apilar. Los meses sin movimientos en un banco van a cero para que la
 * barra exista; el número solo se usa para dibujar.
 */
export function pivotBankMonths(
  rows: BankMonthlyFlow[],
  months: string[],
  banks: string[],
  metric: FlowMetric,
): BankChartPoint[] {
  const index = indexBankMonths(rows);
  return months.map((month) => {
    const point: BankChartPoint = { month };
    for (const bank of banks) {
      const cell = bankMonthCell(index, month, bank);
      point[bank] = cell ? toChartValue(cell[metric]) : 0;
    }
    return point;
  });
}

/** Primer y último día de un mes `YYYY-MM`, para filtrar sus movimientos. */
export function monthBounds(month: string): { from: string; to: string } {
  const [yearText, monthText] = month.split("-");
  const year = Number.parseInt(yearText ?? "", 10);
  const monthNumber = Number.parseInt(monthText ?? "", 10);
  // El día 0 del mes siguiente es el último de este, años bisiestos incluidos.
  const lastDay = new Date(Date.UTC(year, monthNumber, 0)).getUTCDate();
  const padded = String(monthNumber).padStart(2, "0");
  return {
    from: `${year}-${padded}-01`,
    to: `${year}-${padded}-${String(lastDay).padStart(2, "0")}`,
  };
}

const MONTH_NAMES = [
  "enero", "febrero", "marzo", "abril", "mayo", "junio",
  "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre",
];

/** "2026-07" -> { name: "julio", year: "2026" } */
export function monthParts(month: string): { name: string; year: string } {
  const [year = "", monthNumber = ""] = month.split("-");
  return { name: MONTH_NAMES[Number.parseInt(monthNumber, 10) - 1] ?? monthNumber, year };
}

/** Los doce meses de un año, en `YYYY-MM`. */
export function monthsOfYear(year: string): string[] {
  return MONTH_NAMES.map((_, index) => `${year}-${String(index + 1).padStart(2, "0")}`);
}

/** Años con algún movimiento, del más antiguo al más reciente. */
export function yearsOf(months: string[]): string[] {
  return [...new Set(months.map((month) => month.slice(0, 4)))].sort();
}

/**
 * Mes que se enseña: el elegido si sigue teniendo movimientos (se puede haber
 * deshecho su importación) y, si no, el más reciente.
 */
export function resolveMonth(months: string[], selected: string | null): string | null {
  if (selected !== null && months.includes(selected)) return selected;
  return months[months.length - 1] ?? null;
}

/** Al cambiar de año se mantiene el mes si existe; si no, el último de ese año. */
export function monthInYear(months: string[], current: string, year: string): string | null {
  const sameMonth = `${year}${current.slice(4)}`;
  if (months.includes(sameMonth)) return sameMonth;
  return resolveMonth(months.filter((month) => month.startsWith(`${year}-`)), null);
}
