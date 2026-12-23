import { useCallback, useMemo, useState } from "react";

import { ImportDialog } from "./components/ImportDialog";
import { useAsync } from "./hooks/useAsync";
import { useBankSync } from "./hooks/useBankSync";
import { api } from "./lib/ipc";
import { formatMonth } from "./lib/money";
import { monthBounds } from "./lib/months";
import { PERIODS, buildPeriod, periodFilter, type PeriodId } from "./lib/period";
import type { Account, Category, Direction, ImportResult, TransactionFilter } from "./types/ipc";
import { DashboardView } from "./views/DashboardView";
import { MonthsView, type MonthDrill } from "./views/MonthsView";
import { RulesView } from "./views/RulesView";
import { SettingsView } from "./views/SettingsView";
import { TransactionsView } from "./views/TransactionsView";

type Section = "dashboard" | "months" | "transactions" | "rules" | "settings";

interface SectionEntry {
  id: Section;
  label: string;
  /** Titular de la vista: la parte en cursiva va en la serif del portfolio. */
  title: string;
  titleAccent: string;
  /** Las vistas que miran un periodo llevan el selector en la cabecera. */
  periodic: boolean;
}

const SECTIONS: SectionEntry[] = [
  { id: "dashboard", label: "Dashboard", title: "Tu dinero,", titleAccent: "de un vistazo", periodic: true },
  { id: "months", label: "Mes a mes", title: "Qué se mueve", titleAccent: "cada mes", periodic: true },
  { id: "transactions", label: "Movimientos", title: "Movimientos", titleAccent: "", periodic: true },
  { id: "rules", label: "Reglas", title: "Reglas", titleAccent: "y asistente", periodic: false },
  { id: "settings", label: "Ajustes", title: "Ajustes", titleAccent: "", periodic: false },
];

/** Lo que se ve en Movimientos al venir de una celda de «Mes a mes». */
interface Drill {
  label: string;
  filter: TransactionFilter;
  direction: Direction | null;
}

export function App() {
  // Importar, deshacer una importación o cambiar el asistente modifica datos
  // por debajo de la vista abierta, que tiene sus propias consultas. Este
  // contador es la señal que las hace recargar sin que App conozca lo que cada
  // una consulta.
  const [dataVersion, setDataVersion] = useState(0);
  const [section, setSection] = useState<Section>("dashboard");
  const [periodId, setPeriodId] = useState<PeriodId>("last-12-months");
  const [importing, setImporting] = useState(false);
  const [lastImport, setLastImport] = useState<ImportResult | null>(null);
  const [onlyPending, setOnlyPending] = useState(false);
  const [drill, setDrill] = useState<Drill | null>(null);

  const accounts = useAsync<Account[]>(() => api.listAccounts(false), []);
  const categories = useAsync<Category[]>(() => api.listCategories(), []);
  const assistant = useAsync(() => api.assistantStatus(), [dataVersion]);

  const period = useMemo(() => buildPeriod(periodId), [periodId]);
  const filter = useMemo(() => periodFilter(period, []), [period]);

  const openTransactions = useCallback((pending: boolean) => {
    setOnlyPending(pending);
    setDrill(null);
    setSection("transactions");
  }, []);

  const openMonthMovements = useCallback(
    ({ month, bank, metric }: MonthDrill) => {
      const { from, to } = monthBounds(month);
      // Un banco puede tener varias cuentas: se filtran todas las suyas.
      const accountIds = bank
        ? (accounts.data ?? [])
            .filter((account) => account.bank === bank)
            .map((account) => account.id)
        : [];
      setOnlyPending(false);
      setDrill({
        label: `${bank ?? "Todos los bancos"} · ${formatMonth(month)}`,
        filter: { ...filter, from, to, accountIds },
        direction: metric === "net" ? null : metric,
      });
      setSection("transactions");
    },
    [accounts.data, filter],
  );

  const current = SECTIONS.find((entry) => entry.id === section) ?? SECTIONS[0]!;
  const sectionNumber = String(SECTIONS.indexOf(current) + 1).padStart(2, "0");

  const invalidateData = useCallback(() => setDataVersion((version) => version + 1), []);

  const reloadAccounts = accounts.reload;
  const handleSynced = useCallback(() => {
    reloadAccounts();
    invalidateData();
  }, [reloadAccounts, invalidateData]);
  const bankSync = useBankSync(dataVersion, handleSynced);

  const handleImported = useCallback(
    (result: ImportResult) => {
      setImporting(false);
      setLastImport(result);
      accounts.reload();
      invalidateData();
    },
    [accounts, invalidateData],
  );

  return (
    <div className="app">
      <nav className="sidebar" data-tauri-drag-region>
        <div className="sidebar__brand" data-tauri-drag-region="deep">
          <span className="sidebar__mark" />
          <span>
            Money<span className="serif">Watcher</span>
          </span>
        </div>

        <span className="label sidebar__section">Índice</span>
        {SECTIONS.map((entry, position) => (
          <button
            key={entry.id}
            type="button"
            className="sidebar__nav-item"
            aria-current={section === entry.id ? "page" : undefined}
            onClick={() => {
              if (entry.id === "transactions") setOnlyPending(false);
              setDrill(null);
              setSection(entry.id);
            }}
          >
            <span className="sidebar__index">{String(position + 1).padStart(2, "0")}</span>
            {entry.label}
          </button>
        ))}

        <div className="sidebar__footer">
          <span className="dot" />
          <span>Local-first. Tus movimientos se guardan solo en este equipo.</span>
        </div>
      </nav>

      <main className="main">
        <header className="topbar" data-tauri-drag-region="deep">
          <div className="topbar__heading">
            <span className="label">
              <b>{sectionNumber}</b> · {current.label}
            </span>
            <h1 className="topbar__title">
              {current.title}
              {current.titleAccent ? (
                <>
                  {" "}
                  <span className="serif">{current.titleAccent}</span>
                </>
              ) : null}
            </h1>
          </div>

          <span className="topbar__spacer" />

          {current.periodic && !drill ? (
            <div className="segmented" role="group" aria-label="Periodo">
              {PERIODS.map((id) => (
                <button
                  key={id}
                  type="button"
                  className="segmented__option"
                  aria-pressed={periodId === id}
                  onClick={() => setPeriodId(id)}
                >
                  {buildPeriod(id).label}
                </button>
              ))}
            </div>
          ) : null}

          <button
            type="button"
            className="button button--primary"
            onClick={() => setImporting(true)}
          >
            Importar extracto
          </button>
        </header>

        <div className="content stack">
          {lastImport ? (
            <div className="banner">
              <span>
                {lastImport.imported} movimientos importados de{" "}
                <strong>{lastImport.import.sourceName}</strong>
                {lastImport.duplicates > 0 ? `, ${lastImport.duplicates} duplicados omitidos` : ""}
                {lastImport.skipped > 0 ? `, ${lastImport.skipped} líneas ilegibles` : ""}.{" "}
                {lastImport.categorization.categorized > 0
                  ? `${lastImport.categorization.categorized} categorizados por reglas.`
                  : ""}
                {lastImport.transfers && lastImport.transfers.linked > 0
                  ? ` ${lastImport.transfers.linked} traspaso(s) reconocidos entre tus cuentas.`
                  : ""}
              </span>
              <span className="topbar__spacer" />
              <button
                type="button"
                className="button button--ghost"
                onClick={() => setLastImport(null)}
              >
                Cerrar
              </button>
            </div>
          ) : null}

          {bankSync.inserted > 0 ? (
            <div className="banner">
              <span>
                {bankSync.inserted === 1
                  ? "1 movimiento nuevo de tus bancos."
                  : `${bankSync.inserted} movimientos nuevos de tus bancos.`}
              </span>
              <span className="topbar__spacer" />
              <button type="button" className="button button--ghost" onClick={bankSync.dismiss}>
                Cerrar
              </button>
            </div>
          ) : null}

          {section !== "settings"
            ? bankSync.warnings.map((warning) => (
                <div key={warning} className="banner banner--warning">
                  <span>{warning}</span>
                  <span className="topbar__spacer" />
                  <button
                    type="button"
                    className="button button--ghost"
                    onClick={() => setSection("settings")}
                  >
                    Ir a Ajustes
                  </button>
                </div>
              ))
            : null}

          {accounts.error ? (
            <div className="banner banner--error">
              No se pudieron cargar las cuentas: {accounts.error}
            </div>
          ) : null}

          {section === "dashboard" ? (
            <DashboardView
              filter={filter}
              dataVersion={dataVersion}
              onReviewPending={() => openTransactions(true)}
            />
          ) : null}

          {section === "months" ? (
            <MonthsView
              filter={filter}
              dataVersion={dataVersion}
              onOpenMovements={openMonthMovements}
            />
          ) : null}

          {section === "transactions" && drill ? (
            <div className="banner">
              <span className="label">Filtro</span>
              <span>{drill.label}</span>
              <span className="topbar__spacer" />
              <button
                type="button"
                className="button"
                onClick={() => {
                  setDrill(null);
                  setSection("months");
                }}
              >
                Volver a mes a mes
              </button>
              <button type="button" className="button button--ghost" onClick={() => setDrill(null)}>
                Quitar filtro
              </button>
            </div>
          ) : null}

          {section === "transactions" ? (
            <TransactionsView
              key={drill?.label ?? "all"}
              accounts={accounts.data ?? []}
              categories={categories.data ?? []}
              baseFilter={drill?.filter ?? filter}
              initialDirection={drill?.direction ?? null}
              dataVersion={dataVersion}
              initialUncategorized={onlyPending}
            />
          ) : null}

          {section === "rules" ? (
            <RulesView
              categories={categories.data ?? []}
              assistantEnabled={assistant.data?.enabled ?? false}
              dataVersion={dataVersion}
            />
          ) : null}

          {section === "settings" ? (
            <SettingsView
              dataVersion={dataVersion}
              onAccountsChanged={() => {
                accounts.reload();
                assistant.reload();
              }}
              onDataChanged={invalidateData}
            />
          ) : null}
        </div>
      </main>

      {importing ? (
        <ImportDialog
          accounts={accounts.data ?? []}
          onClose={() => setImporting(false)}
          onImported={handleImported}
        />
      ) : null}
    </div>
  );
}
