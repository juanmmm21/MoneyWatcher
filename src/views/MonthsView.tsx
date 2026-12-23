import { useMemo, useRef, useState } from "react";

import { useAsync } from "../hooks/useAsync";
import { api } from "../lib/ipc";
import { formatBps, formatMoney, formatMonth, isNegative } from "../lib/money";
import {
  monthBounds,
  monthInYear,
  monthParts,
  monthsOfYear,
  resolveMonth,
  yearsOf,
} from "../lib/months";
import type {
  Account,
  BankMonthlyFlow,
  Category,
  CategorySlice,
  DashboardOverview,
  Direction,
  MonthlyFlow,
  TransactionFilter,
} from "../types/ipc";
import { TransactionsView } from "./TransactionsView";

interface MonthsViewProps {
  accounts: Account[];
  categories: Category[];
  /** Mes elegido (`YYYY-MM`), o `null` para abrir por el más reciente. */
  month: string | null;
  onMonthChange: (month: string) => void;
  dataVersion: number;
}

/** Parte del mes a la que se reduce la lista de movimientos. */
interface Focus {
  label: string;
  accountIds: number[];
  categoryIds: number[];
  uncategorized: boolean;
  direction: Direction | null;
}

/** Los totales viajan con su mes para no rotular un mes con cifras de otro. */
interface MonthReport {
  month: string;
  overview: DashboardOverview;
}

/** Un mes, y solo ese mes: totales, bancos, categorías y sus movimientos. */
export function MonthsView({
  accounts,
  categories,
  month: selected,
  onMonthChange,
  dataVersion,
}: MonthsViewProps) {
  const history = useAsync<MonthlyFlow[]>(() => api.monthlyFlow({}), [dataVersion]);
  const months = useMemo(() => (history.data ?? []).map((flow) => flow.month), [history.data]);
  const month = resolveMonth(months, selected);

  if (history.error) {
    return <div className="banner banner--error">No se pudieron cargar los meses: {history.error}</div>;
  }
  if (!history.data) {
    return <div className="muted">Cargando…</div>;
  }
  if (month === null) {
    return (
      <div className="card">
        <div className="empty">
          <span className="empty__title">Todavía no hay movimientos</span>
          <span>Importa un extracto o conecta un banco para ver tus meses.</span>
        </div>
      </div>
    );
  }

  return (
    <div className="stack" style={{ gap: 20 }}>
      <MonthPicker months={months} month={month} onChange={onMonthChange} />
      <MonthDetail
        month={month}
        accounts={accounts}
        categories={categories}
        dataVersion={dataVersion}
      />
    </div>
  );
}

interface MonthPickerProps {
  months: string[];
  month: string;
  onChange: (month: string) => void;
}

function MonthPicker({ months, month, onChange }: MonthPickerProps) {
  const { name, year } = monthParts(month);
  const position = months.indexOf(month);
  const previous = months[position - 1];
  const next = months[position + 1];
  const years = yearsOf(months);

  return (
    <div className="months-picker">
      <button
        type="button"
        className="button"
        aria-label="Mes anterior"
        disabled={!previous}
        onClick={() => previous && onChange(previous)}
      >
        ←
      </button>
      <h2 className="months-picker__name" aria-live="polite">
        {name.charAt(0).toUpperCase() + name.slice(1)} <span className="serif">{year}</span>
      </h2>
      <button
        type="button"
        className="button"
        aria-label="Mes siguiente"
        disabled={!next}
        onClick={() => next && onChange(next)}
      >
        →
      </button>

      <span className="topbar__spacer" />

      {years.length > 1 ? (
        <div className="segmented" role="group" aria-label="Año">
          {years.map((option) => (
            <button
              key={option}
              type="button"
              className="segmented__option"
              aria-pressed={option === year}
              onClick={() => {
                const target = monthInYear(months, month, option);
                if (target) onChange(target);
              }}
            >
              {option}
            </button>
          ))}
        </div>
      ) : null}

      <div className="segmented" role="group" aria-label="Mes">
        {monthsOfYear(year).map((option) => (
          <button
            key={option}
            type="button"
            className="segmented__option"
            aria-label={monthParts(option).name}
            aria-pressed={option === month}
            disabled={!months.includes(option)}
            title={months.includes(option) ? undefined : "Sin movimientos"}
            onClick={() => onChange(option)}
          >
            {formatMonth(option).split(" ")[0]}
          </button>
        ))}
      </div>
    </div>
  );
}

interface MonthDetailProps {
  month: string;
  accounts: Account[];
  categories: Category[];
  dataVersion: number;
}

function MonthDetail({ month, accounts, categories, dataVersion }: MonthDetailProps) {
  const [focused, setFocused] = useState<{ month: string; focus: Focus } | null>(null);
  const movements = useRef<HTMLElement>(null);

  const report = useAsync<MonthReport>(
    async () => ({ month, overview: await api.dashboardOverview(monthBounds(month)) }),
    [month, dataVersion],
  );

  // Lo señalado en un mes no vale para otro: al cambiar de mes se ve entero.
  const focus = focused?.month === month ? focused.focus : null;

  const listFilter = useMemo<TransactionFilter>(
    () => ({
      ...monthBounds(month),
      accountIds: focus?.accountIds ?? [],
      categoryIds: focus?.categoryIds ?? [],
    }),
    [month, focus],
  );

  if (report.error) {
    return <div className="banner banner--error">No se pudo cargar el mes: {report.error}</div>;
  }
  if (!report.data) {
    return <div className="muted">Cargando…</div>;
  }

  const { overview } = report.data;

  const toggleFocus = (next: Focus) => {
    if (focus?.label === next.label) {
      setFocused(null);
      return;
    }
    setFocused({ month, focus: next });
    movements.current?.scrollIntoView({ behavior: "smooth", block: "start" });
  };

  return (
    <>
      <MonthTotals overview={overview} />

      <BankTable
        rows={overview.bankMonths}
        accounts={accounts}
        activeLabel={focus?.label ?? null}
        onFocus={toggleFocus}
      />

      <div className="grid-two" style={{ alignItems: "start" }}>
        <CategoryList
          title="En qué se ha ido"
          empty="Ningún gasto este mes."
          slices={overview.expensesByCategory}
          direction="expense"
          activeLabel={focus?.label ?? null}
          onFocus={toggleFocus}
        />
        <CategoryList
          title="De dónde ha entrado"
          empty="Ningún ingreso este mes."
          slices={overview.incomeByCategory}
          direction="income"
          activeLabel={focus?.label ?? null}
          onFocus={toggleFocus}
        />
      </div>

      <section ref={movements} className="stack" aria-label="Movimientos del mes">
        <div className="row">
          <h3 className="card__title">Movimientos{focus ? ` · ${focus.label}` : " del mes"}</h3>
          <span className="topbar__spacer" />
          {focus ? (
            <button type="button" className="button" onClick={() => setFocused(null)}>
              Ver todo el mes
            </button>
          ) : null}
        </div>
        <TransactionsView
          key={`${month}|${focus?.label ?? ""}`}
          accounts={accounts}
          categories={categories}
          baseFilter={listFilter}
          initialDirection={focus?.direction ?? null}
          initialUncategorized={focus?.uncategorized ?? false}
          dataVersion={dataVersion}
          onCategorized={report.reload}
        />
      </section>
    </>
  );
}

function MonthTotals({ overview }: { overview: DashboardOverview }) {
  const { income, expense, net, savingsRateBps } = overview.totals;

  return (
    <div className="kpis">
      <div className="stat">
        <span className="stat__label">Ha entrado</span>
        <span className="stat__value tabular amount--income">{formatMoney(income)}</span>
      </div>
      <div className="stat">
        <span className="stat__label">Has gastado</span>
        <span className="stat__value tabular amount--expense">{formatMoney(expense)}</span>
      </div>
      <div className="stat">
        <span className="stat__label">Diferencia</span>
        <span
          className={`stat__value tabular ${isNegative(net) ? "amount--expense" : "amount--income"}`}
        >
          {formatMoney(net, { showSign: true })}
        </span>
      </div>
      <div className="stat">
        <span className="stat__label">Ahorro</span>
        <span className="stat__value tabular">
          {income === "0.00" ? "—" : formatBps(savingsRateBps)}
        </span>
        <span className="stat__hint">de lo que ha entrado</span>
      </div>
    </div>
  );
}

interface FocusProps {
  activeLabel: string | null;
  onFocus: (focus: Focus) => void;
}

interface BankTableProps extends FocusProps {
  rows: BankMonthlyFlow[];
  accounts: Account[];
}

function BankTable({ rows, accounts, activeLabel, onFocus }: BankTableProps) {
  const figure = (row: BankMonthlyFlow, direction: Direction | null, amount: string) => {
    // Un banco puede tener varias cuentas: se filtran todas las suyas. Si están
    // archivadas no hay con qué filtrar, y una lista vacía significaría «todas».
    const accountIds = accounts
      .filter((account) => account.bank.toLowerCase() === row.bank.toLowerCase())
      .map((account) => account.id);
    const side = direction === "income" ? "ingresos" : direction === "expense" ? "gastos" : "todo";
    const label = `${row.bank}, ${side}`;
    return (
      <button
        type="button"
        className={amount === "0.00" ? "figure figure--zero" : "figure"}
        aria-label={`${label}: ${formatMoney(amount)}`}
        aria-pressed={activeLabel === label}
        disabled={accountIds.length === 0}
        onClick={() =>
          onFocus({ label, accountIds, categoryIds: [], uncategorized: false, direction })
        }
      >
        {formatMoney(amount, { showSign: direction === null })}
      </button>
    );
  };

  return (
    <div className="card">
      <div className="card__header">
        <h3 className="card__title">En cada banco</h3>
        <span className="small muted">Pulsa un importe para ver sus movimientos</span>
      </div>
      <div className="card__body" style={{ padding: 0 }}>
        <table className="table">
          <thead>
            <tr>
              <th>Banco</th>
              <th className="table__amount">Ha entrado</th>
              <th className="table__amount">Has gastado</th>
              <th className="table__amount">Diferencia</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => (
              <tr key={row.bank}>
                <td>{row.bank}</td>
                <td className="table__amount amount--income">
                  {figure(row, "income", row.income)}
                </td>
                <td className="table__amount amount--expense">
                  {figure(row, "expense", row.expense)}
                </td>
                <td className="table__amount">{figure(row, null, row.net)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}

interface CategoryListProps extends FocusProps {
  title: string;
  empty: string;
  slices: CategorySlice[];
  direction: Direction;
}

function CategoryList({
  title,
  empty,
  slices,
  direction,
  activeLabel,
  onFocus,
}: CategoryListProps) {
  return (
    <div className="card">
      <div className="card__header">
        <h3 className="card__title">{title}</h3>
      </div>
      <div className="card__body">
        {slices.length === 0 ? <span className="small muted">{empty}</span> : null}
        <ul className="slices">
          {slices.map((slice) => {
            const label = `${slice.name}, ${direction === "income" ? "ingresos" : "gastos"}`;
            return (
              <li key={slice.categoryId ?? "none"}>
                <button
                  type="button"
                  className="slices__item"
                  aria-pressed={activeLabel === label}
                  onClick={() =>
                    onFocus({
                      label,
                      accountIds: [],
                      categoryIds: slice.categoryId === null ? [] : [slice.categoryId],
                      uncategorized: slice.categoryId === null,
                      direction,
                    })
                  }
                >
                  <span className="slices__line">
                    <span>{slice.name}</span>
                    <span className="small muted">{formatBps(slice.shareBps)}</span>
                    <span>{formatMoney(slice.total)}</span>
                  </span>
                  <span
                    className="slices__bar"
                    style={{ width: `${slice.shareBps / 100}%`, background: slice.color }}
                  />
                </button>
              </li>
            );
          })}
        </ul>
      </div>
    </div>
  );
}
