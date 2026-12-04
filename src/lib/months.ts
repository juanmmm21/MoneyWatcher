import { toChartValue } from "./money";
import type { BankMonthlyFlow, CategoryMonthlySpend, MoneyString } from "../types/ipc";

/**
 * Presentación de la vista «Mes a mes». Aquí no se suma dinero: el núcleo ya
 * devuelve cada celda calculada y esto solo la coloca en su fila y columna.
 */

/** Qué lado del flujo se está mirando en la rejilla de bancos. */
export type FlowMetric = "expense" | "income" | "net";

export const FLOW_METRICS: { id: FlowMetric; label: string }[] = [
  { id: "expense", label: "Gastos" },
  { id: "income", label: "Ingresos" },
  { id: "net", label: "Balance" },
];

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

/** Índice de gasto categoría × mes. La clave de categoría es su id o `null`. */
export function indexCategoryMonths(
  rows: CategoryMonthlySpend[],
): Map<string, CategoryMonthlySpend> {
  return new Map(rows.map((row) => [cellKey(row.month, String(row.categoryId)), row]));
}

export function categoryMonthCell(
  index: Map<string, CategoryMonthlySpend>,
  month: string,
  categoryId: number | null,
): CategoryMonthlySpend | undefined {
  return index.get(cellKey(month, String(categoryId)));
}

/**
 * Intensidad de 0 a 1 de una celda del mapa de calor frente a la mayor de la
 * rejilla. Es solo un tono de color, nunca una cifra que se enseñe.
 */
export function heatIntensity(total: MoneyString, largest: number): number {
  if (largest <= 0) return 0;
  const value = toChartValue(total);
  if (!Number.isFinite(value) || value <= 0) return 0;
  return Math.min(1, value / largest);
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
