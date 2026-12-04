import { useMemo } from "react";
import {
  Bar,
  BarChart,
  CartesianGrid,
  ReferenceLine,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";

import { formatMoney, formatMonth } from "../lib/money";
import {
  bankColor,
  bankMonthCell,
  indexBankMonths,
  pivotBankMonths,
  type FlowMetric,
} from "../lib/months";
import type { BankMonthlyFlow } from "../types/ipc";

interface BankMonthlyChartProps {
  rows: BankMonthlyFlow[];
  months: string[];
  /** Bancos en el orden en que se apilan y se colorean. */
  banks: string[];
  metric: FlowMetric;
  /** Altura mínima: el widget la hereda de su caja y la vista fija la suya. */
  minHeight?: number;
}

/**
 * Barras apiladas de cada banco mes a mes. Responde a «¿cuánto he gastado este
 * mes en cada banco?» sin tener que abrir los extractos uno por uno.
 */
export function BankMonthlyChart({
  rows,
  months,
  banks,
  metric,
  minHeight = 220,
}: BankMonthlyChartProps) {
  const data = useMemo(
    () => pivotBankMonths(rows, months, banks, metric),
    [rows, months, banks, metric],
  );
  const index = useMemo(() => indexBankMonths(rows), [rows]);

  return (
    <ResponsiveContainer width="100%" height="100%" minHeight={minHeight}>
      <BarChart data={data} margin={{ top: 8, right: 4, bottom: 0, left: 4 }} stackOffset="sign">
        <CartesianGrid stroke="var(--line)" vertical={false} />
        <XAxis
          dataKey="month"
          tickLine={false}
          axisLine={false}
          tickFormatter={(month: string) => formatMonth(month).split(" ")[0] ?? month}
        />
        <YAxis
          tickLine={false}
          axisLine={false}
          width={64}
          tickFormatter={(value: number) => formatMoney(String(Math.round(value)), { compact: true })}
        />
        {metric === "net" ? <ReferenceLine y={0} stroke="var(--line-2)" /> : null}
        <Tooltip
          cursor={{ fill: "var(--bg-2)" }}
          content={({ active, label }) => {
            if (!active || typeof label !== "string") return null;
            return (
              <div className="chart-tooltip">
                <strong>{formatMonth(label)}</strong>
                {banks.map((bank, position) => {
                  const cell = bankMonthCell(index, label, bank);
                  return (
                    <div key={bank} className="chart-tooltip__row">
                      <span className="row" style={{ gap: 7 }}>
                        <span className="badge__dot" style={{ background: bankColor(position) }} />
                        {bank}
                      </span>
                      <span className="tabular">{cell ? formatMoney(cell[metric]) : "—"}</span>
                    </div>
                  );
                })}
              </div>
            );
          }}
        />
        {banks.map((bank, position) => (
          <Bar
            key={bank}
            dataKey={bank}
            stackId="banks"
            fill={bankColor(position)}
            maxBarSize={34}
            // Solo la última serie lleva las esquinas redondeadas, si no la
            // pila parecería un montón de pastillas sueltas.
            radius={position === banks.length - 1 ? [4, 4, 0, 0] : 0}
          />
        ))}
      </BarChart>
    </ResponsiveContainer>
  );
}

export function BankLegend({ banks }: { banks: string[] }) {
  return (
    <div className="legend">
      {banks.map((bank, position) => (
        <span key={bank} className="legend__item">
          <span className="badge__dot" style={{ background: bankColor(position) }} />
          {bank}
        </span>
      ))}
    </div>
  );
}
