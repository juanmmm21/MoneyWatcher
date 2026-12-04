import { formatBps, formatMoney } from "../lib/money";
import type { FlowTotals } from "../types/ipc";

import { WidgetFrame } from "./WidgetFrame";

interface TotalsWidgetProps {
  title: string;
  totals: FlowTotals;
}

/** Los cuatro números que resumen el periodo: entra, sale, queda y qué parte se ahorra. */
export function TotalsWidget({ title, totals }: TotalsWidgetProps) {
  const netIsPositive = !totals.net.startsWith("-");

  return (
    <WidgetFrame title={title}>
      <div style={{ display: "grid", gridTemplateColumns: "repeat(2, minmax(0, 1fr))", gap: 22 }}>
        <div className="stat">
          <span className="stat__label">Ingresos</span>
          <span className="stat__value tabular amount--income">
            {formatMoney(totals.income)}
          </span>
        </div>
        <div className="stat">
          <span className="stat__label">Gastos</span>
          <span className="stat__value tabular amount--expense">
            {formatMoney(totals.expense)}
          </span>
        </div>
        <div className="stat">
          <span className="stat__label">Balance del periodo</span>
          <span
            className={`stat__value tabular ${netIsPositive ? "amount--income" : "amount--expense"}`}
          >
            {formatMoney(totals.net)}
          </span>
        </div>
        <div className="stat">
          <span className="stat__label">Tasa de ahorro</span>
          <span className="stat__value tabular">{formatBps(totals.savingsRateBps)}</span>
          <span className="stat__hint">de lo ingresado en el periodo</span>
        </div>
      </div>
    </WidgetFrame>
  );
}
