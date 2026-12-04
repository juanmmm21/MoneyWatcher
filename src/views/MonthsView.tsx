import { useMemo, useState } from "react";

import { BankLegend, BankMonthlyChart } from "../components/BankMonthlyChart";
import { useAsync } from "../hooks/useAsync";
import { api } from "../lib/ipc";
import { formatMoney, formatMonth, isNegative, toChartValue } from "../lib/money";
import {
  FLOW_METRICS,
  bankColor,
  bankMonthCell,
  categoryMonthCell,
  heatIntensity,
  indexBankMonths,
  indexCategoryMonths,
  type FlowMetric,
} from "../lib/months";
import type { MonthComparison, MonthlyAnalysis, TransactionFilter } from "../types/ipc";

/** Cuántas categorías caben en el mapa de calor antes de que deje de leerse. */
const HEATMAP_CATEGORIES = 10;
/** Cuántos cambios se enseñan del último mes frente a la media. */
const VISIBLE_CHANGES = 6;

/** Lo que pide la vista para abrir los movimientos que forman una celda. */
export interface MonthDrill {
  month: string;
  /** `null` es la columna de total: todos los bancos. */
  bank: string | null;
  /** Lo que se miraba en la rejilla, para abrir solo esos movimientos. */
  metric: FlowMetric;
}

interface MonthsViewProps {
  filter: TransactionFilter;
  dataVersion: number;
  onOpenMovements: (drill: MonthDrill) => void;
}

/**
 * Mes a mes: qué entra y qué sale de cada banco cada mes, en qué categorías se
 * va el dinero y cómo ha ido el último mes cerrado frente a los anteriores.
 */
export function MonthsView({ filter, dataVersion, onOpenMovements }: MonthsViewProps) {
  const [metric, setMetric] = useState<FlowMetric>("expense");

  const analysis = useAsync<MonthlyAnalysis>(
    () => api.monthlyAnalysis(filter),
    [JSON.stringify(filter), dataVersion],
  );

  if (analysis.error) {
    return <div className="banner banner--error">No se pudo cargar el análisis: {analysis.error}</div>;
  }
  if (!analysis.data) {
    return <div className="muted">Cargando…</div>;
  }

  const data = analysis.data;
  if (data.months.length === 0) {
    return (
      <div className="card">
        <div className="empty">
          <span className="empty__title">Todavía no hay movimientos en este periodo</span>
          <span>Importa un extracto o amplía el periodo para ver tus meses.</span>
        </div>
      </div>
    );
  }

  const banks = data.bankTotals.map((summary) => summary.bank);

  return (
    <div className="stack" style={{ gap: 20 }}>
      {data.comparison ? <ComparisonCard comparison={data.comparison} /> : null}

      <div className="card">
        <div className="card__header">
          <h3 className="card__title">Por banco y mes</h3>
          <div className="segmented" role="group" aria-label="Qué mirar">
            {FLOW_METRICS.map((option) => (
              <button
                key={option.id}
                type="button"
                className="segmented__option"
                aria-pressed={metric === option.id}
                onClick={() => setMetric(option.id)}
              >
                {option.label}
              </button>
            ))}
          </div>
        </div>
        <div className="card__body" style={{ display: "grid", gap: 14 }}>
          <BankLegend banks={banks} />
          <div style={{ height: 260 }}>
            <BankMonthlyChart
              rows={data.bankMonths}
              months={data.months}
              banks={banks}
              metric={metric}
              minHeight={260}
            />
          </div>
        </div>
      </div>

      <BankMatrix data={data} banks={banks} metric={metric} onOpenMovements={onOpenMovements} />

      <CategoryHeatmap data={data} />
    </div>
  );
}

function ComparisonCard({ comparison }: { comparison: MonthComparison }) {
  const spentMore = !isNegative(comparison.difference) && comparison.difference !== "0.00";
  const months = comparison.baselineMonths.length;
  const changes = comparison.changes
    .filter((change) => change.difference !== "0.00")
    .slice(0, VISIBLE_CHANGES);

  return (
    <div className="card">
      <div className="card__body" style={{ display: "grid", gap: 22, padding: 22 }}>
        <div style={{ display: "grid", gap: 10 }}>
          <span className="label">
            Último mes cerrado · <span className="accent">{formatMonth(comparison.month)}</span>
          </span>
          <p className="headline">
            Gastaste <span className="tabular">{formatMoney(comparison.currentExpense)}</span>,{" "}
            <span className={`serif ${spentMore ? "amount--expense" : "amount--income"}`}>
              {formatMoney(absolute(comparison.difference))} {spentMore ? "más" : "menos"}
            </span>{" "}
            que tu media de {months === 1 ? "el mes anterior" : `los ${months} meses anteriores`}.
          </p>
        </div>

        <div className="kpis">
          <div className="stat">
            <span className="stat__label">Gasto del mes</span>
            <span className="stat__value">{formatMoney(comparison.currentExpense)}</span>
          </div>
          <div className="stat">
            <span className="stat__label">Media de referencia</span>
            <span className="stat__value">{formatMoney(comparison.baselineExpense)}</span>
            <span className="stat__hint">
              {formatMonth(comparison.baselineMonths[0] ?? comparison.month)} –{" "}
              {formatMonth(comparison.baselineMonths[months - 1] ?? comparison.month)}
            </span>
          </div>
          <div className="stat">
            <span className="stat__label">Diferencia</span>
            <span className={`stat__value ${spentMore ? "amount--expense" : "amount--income"}`}>
              {formatMoney(comparison.difference, { showSign: true })}
            </span>
          </div>
          <div className="stat">
            <span className="stat__label">Categorías que cambian</span>
            <span className="stat__value">
              {comparison.changes.filter((change) => change.difference !== "0.00").length}
            </span>
          </div>
        </div>

        {changes.length > 0 ? (
          <div style={{ display: "grid", gap: 6 }}>
            <span className="label">Lo que más se ha movido</span>
            <ul className="changes">
              {changes.map((change) => {
                const more = !isNegative(change.difference);
                return (
                  <li key={change.categoryId ?? change.name} className="changes__item">
                    <span className="row" style={{ minWidth: 0 }}>
                      <span className="badge__dot" style={{ background: change.color }} />
                      <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                        {change.name}
                      </span>
                    </span>
                    <span className="small muted tabular">
                      {formatMoney(change.current)} · media {formatMoney(change.baseline)}
                    </span>
                    <span
                      className={`changes__delta tabular ${more ? "amount--expense" : "amount--income"}`}
                    >
                      {formatMoney(change.difference, { showSign: true })}
                    </span>
                  </li>
                );
              })}
            </ul>
          </div>
        ) : null}
      </div>
    </div>
  );
}

interface BankMatrixProps {
  data: MonthlyAnalysis;
  banks: string[];
  metric: FlowMetric;
  onOpenMovements: (drill: MonthDrill) => void;
}

/** La rejilla mes × banco: cada celda abre los movimientos que la forman. */
function BankMatrix({ data, banks, metric, onOpenMovements }: BankMatrixProps) {
  const index = useMemo(() => indexBankMonths(data.bankMonths), [data.bankMonths]);
  const monthTotals = useMemo(
    () => new Map(data.monthTotals.map((total) => [total.month, total])),
    [data.monthTotals],
  );
  // Lo más reciente arriba: es lo primero que se busca.
  const months = [...data.months].reverse();
  const metricLabel = FLOW_METRICS.find((option) => option.id === metric)?.label ?? "";

  return (
    <div className="card">
      <div className="card__header">
        <h3 className="card__title">
          {metricLabel} de cada banco, mes a mes
        </h3>
        <span className="small muted">Pulsa una cifra para ver sus movimientos</span>
      </div>
      <div className="card__body" style={{ padding: 0, maxHeight: 520 }}>
        <table className="table matrix">
          <thead>
            <tr>
              <th>Mes</th>
              {banks.map((bank, position) => (
                <th key={bank} className="table__amount">
                  <span className="row" style={{ justifyContent: "flex-end", gap: 7 }}>
                    <span className="badge__dot" style={{ background: bankColor(position) }} />
                    {bank}
                  </span>
                </th>
              ))}
              <th className="table__amount">Total</th>
            </tr>
          </thead>
          <tbody>
            {months.map((month) => {
              const total = monthTotals.get(month);
              return (
                <tr key={month}>
                  <td className="mono small">{formatMonth(month)}</td>
                  {banks.map((bank) => {
                    const cell = bankMonthCell(index, month, bank);
                    return (
                      <td key={bank} className="table__amount">
                        {cell ? (
                          <button
                            type="button"
                            className={`matrix__cell ${amountClass(cell[metric], metric)}`}
                            onClick={() => onOpenMovements({ month, bank, metric })}
                          >
                            {formatMoney(cell[metric])}
                          </button>
                        ) : (
                          <span className="matrix__empty">—</span>
                        )}
                      </td>
                    );
                  })}
                  <td className="table__amount">
                    {total ? (
                      <button
                        type="button"
                        className="matrix__cell matrix__total"
                        onClick={() => onOpenMovements({ month, bank: null, metric })}
                      >
                        {formatMoney(total[metric])}
                      </button>
                    ) : (
                      <span className="matrix__empty">—</span>
                    )}
                  </td>
                </tr>
              );
            })}
          </tbody>
          <tfoot>
            <tr>
              <td className="label">Periodo</td>
              {data.bankTotals.map((summary) => (
                <td key={summary.bank} className="table__amount">
                  {formatMoney(summary[metric])}
                </td>
              ))}
              <td className="table__amount">{formatMoney(data.totals[metric])}</td>
            </tr>
          </tfoot>
        </table>
      </div>
    </div>
  );
}

/** Categoría × mes, con el tono de cada celda según lo que pesa en la rejilla. */
function CategoryHeatmap({ data }: { data: MonthlyAnalysis }) {
  const index = useMemo(() => indexCategoryMonths(data.categoryMonths), [data.categoryMonths]);
  const categories = data.expenseCategories.slice(0, HEATMAP_CATEGORIES);
  const largest = Math.max(0, ...data.categoryMonths.map((cell) => toChartValue(cell.total)));

  if (categories.length === 0) return null;

  return (
    <div className="card">
      <div className="card__header">
        <h3 className="card__title">En qué se va cada mes</h3>
        <span className="small muted">
          {data.expenseCategories.length > HEATMAP_CATEGORIES
            ? `Las ${HEATMAP_CATEGORIES} categorías con más gasto`
            : "Gasto por categoría"}
        </span>
      </div>
      <div className="card__body" style={{ padding: "6px 4px" }}>
        <table className="table matrix heat">
          <thead>
            <tr>
              <th>Categoría</th>
              {data.months.map((month) => (
                <th key={month} className="table__amount">
                  {formatMonth(month).split(" ")[0]}
                </th>
              ))}
              <th className="table__amount">Periodo</th>
            </tr>
          </thead>
          <tbody>
            {categories.map((category) => (
              <tr key={category.categoryId ?? category.name}>
                <td>
                  <span className="row" style={{ gap: 8, whiteSpace: "nowrap" }}>
                    <span className="badge__dot" style={{ background: category.color }} />
                    {category.name}
                  </span>
                </td>
                {data.months.map((month) => {
                  const cell = categoryMonthCell(index, month, category.categoryId);
                  const intensity = cell ? heatIntensity(cell.total, largest) : 0;
                  return (
                    <td key={month} className="heat__cell">
                      <span
                        className="heat__swatch"
                        title={cell ? `${formatMonth(month)} · ${formatMoney(cell.total)}` : undefined}
                        style={{
                          background: cell
                            ? `color-mix(in srgb, var(--expense) ${Math.round(8 + intensity * 62)}%, transparent)`
                            : "transparent",
                          color: cell ? undefined : "var(--fg-3)",
                        }}
                      >
                        {cell ? formatMoney(cell.total, { compact: true }) : "·"}
                      </span>
                    </td>
                  );
                })}
                <td className="table__amount tabular matrix__total">
                  {formatMoney(category.total, { compact: true })}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}

function absolute(amount: string): string {
  return amount.startsWith("-") ? amount.slice(1) : amount;
}

function amountClass(amount: string, metric: FlowMetric): string {
  // Un cero no es ni ingreso ni gasto: pintarlo de color llama la atención
  // sobre algo que no ha pasado.
  if (amount === "0.00") return "matrix__empty";
  if (metric === "income") return "amount--income";
  if (metric === "expense") return "amount--expense";
  return isNegative(amount) ? "amount--expense" : "";
}
