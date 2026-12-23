import { useMemo } from "react";

import { BankLegend, BankMonthlyChart } from "../components/BankMonthlyChart";
import type { BankMonthlyFlow } from "../types/ipc";

import { WidgetEmpty, WidgetFrame } from "./WidgetFrame";

interface BankMonthlyWidgetProps {
  title: string;
  rows: BankMonthlyFlow[];
}

/** Lo que sale de cada banco cada mes, apilado. Cada mes por separado está en «Mes a mes». */
export function BankMonthlyWidget({ title, rows }: BankMonthlyWidgetProps) {
  // Las filas ya vienen ordenadas por mes y banco; aquí solo se sacan las
  // listas de ejes sin repetir.
  const months = useMemo(() => [...new Set(rows.map((row) => row.month))], [rows]);
  const banks = useMemo(
    () =>
      [...new Set(rows.map((row) => row.bank))].sort((left, right) =>
        left.localeCompare(right, "es", { sensitivity: "base" }),
      ),
    [rows],
  );

  if (rows.length === 0) {
    return (
      <WidgetFrame title={title}>
        <WidgetEmpty message="Todavía no hay movimientos en este periodo." />
      </WidgetFrame>
    );
  }

  return (
    <WidgetFrame title={title} actions={<BankLegend banks={banks} />}>
      <BankMonthlyChart rows={rows} months={months} banks={banks} metric="expense" minHeight={180} />
    </WidgetFrame>
  );
}
