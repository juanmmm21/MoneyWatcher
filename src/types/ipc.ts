/**
 * Contrato con el núcleo Rust. Estos tipos son el espejo exacto de los DTOs que
 * devuelven los comandos de Tauri: si cambia uno en Rust, se actualiza aquí en
 * el mismo commit.
 *
 * Los importes viajan siempre como cadena decimal ("-1234.56") y nunca como
 * number, para que ningún redondeo de coma flotante toque el dinero.
 */

export type MoneyString = string;
export type IsoDate = string;

export type AccountKind = "checking" | "savings" | "credit" | "cash" | "investment";
export type CategoryKind = "income" | "expense" | "transfer";
export type Direction = "income" | "expense";
export type TransactionSource = "imported" | "manual";
export type RuleMatcher = "contains" | "starts_with" | "ends_with" | "equals";
export type RuleOrigin = "user" | "learned" | "assistant";

export interface Account {
  id: number;
  name: string;
  bank: string;
  kind: AccountKind;
  archived: boolean;
  /** Cuántos movimientos hay guardados en la cuenta. No es un saldo. */
  transactions: number;
}

export interface NewAccount {
  name: string;
  bank: string;
  kind: AccountKind;
}

export interface Category {
  id: number;
  name: string;
  kind: CategoryKind;
  color: string;
  isSystem: boolean;
}

export interface Transaction {
  id: number;
  accountId: number;
  bookedOn: IsoDate;
  valueOn: IsoDate | null;
  description: string;
  counterparty: string | null;
  amount: MoneyString;
  balanceAfter: MoneyString | null;
  categoryId: number | null;
  notes: string | null;
  source: TransactionSource;
  importId: number | null;
  fingerprint: string;
}

export interface TransactionFilter {
  accountIds?: number[];
  categoryIds?: number[];
  from?: IsoDate | null;
  to?: IsoDate | null;
  direction?: Direction | null;
  search?: string | null;
  uncategorizedOnly?: boolean;
  limit?: number | null;
  offset?: number | null;
  /**
   * Deja fuera las dos caras de los traspasos reconocidos. Lo fija el núcleo a
   * partir del ajuste del usuario: las vistas no lo mandan.
   */
  excludeTransfers?: boolean;
}


export interface TransactionPage {
  transactions: Transaction[];
  total: number;
  /** Cuáles de estos movimientos son una de las caras de un traspaso. */
  transferIds: number[];
}

/** Los dos movimientos que forman un traspaso entre cuentas propias. */
export interface TransferLink {
  id: number;
  /** El usuario ha dicho que no es un traspaso: vuelve a contar en las sumas. */
  dismissed: boolean;
  outgoingId: number;
  incomingId: number;
  bookedOn: IsoDate;
  /** Días entre el cargo y el abono. */
  dayGap: number;
  /** Lo movido, en positivo. */
  amount: MoneyString;
  fromAccount: string;
  toAccount: string;
  outgoingDescription: string;
  incomingDescription: string;
}

export interface TransferDetection {
  /** Pares nuevos encontrados en la última pasada. */
  linked: number;
  /** Traspasos reconocidos en total, sin contar los descartados. */
  active: number;
}

export interface TransferSettings {
  enabled: boolean;
  active: number;
  windowDays: number;
  links: TransferLink[];
}

export interface Rule {
  id: number;
  matcher: RuleMatcher;
  pattern: string;
  accountId: number | null;
  direction: Direction | null;
  minAmount: MoneyString | null;
  maxAmount: MoneyString | null;
  categoryId: number;
  priority: number;
  origin: RuleOrigin;
  hits: number;
}

export interface NewRule {
  matcher: RuleMatcher;
  pattern: string;
  accountId: number | null;
  direction: Direction | null;
  minAmount: MoneyString | null;
  maxAmount: MoneyString | null;
  categoryId: number;
  priority: number;
  origin: RuleOrigin;
}

export interface CategorizationSummary {
  categorized: number;
  pending: number;
}

export interface CorrectionResult {
  learnedRule: Rule | null;
  applied: CategorizationSummary;
}

export interface FlowTotals {
  income: MoneyString;
  expense: MoneyString;
  net: MoneyString;
  savingsRateBps: number;
}

export interface MonthlyFlow {
  month: string;
  income: MoneyString;
  expense: MoneyString;
  net: MoneyString;
}

export interface CategorySlice {
  categoryId: number | null;
  name: string;
  color: string;
  total: MoneyString;
  shareBps: number;
  transactions: number;
}

export interface BankSummary {
  bank: string;
  accounts: number;
  income: MoneyString;
  expense: MoneyString;
  /** Lo movido en el periodo (ingresos − gastos). No es el saldo del banco. */
  net: MoneyString;
}

export interface CounterpartyTotal {
  label: string;
  total: MoneyString;
  transactions: number;
}

export interface DashboardOverview {
  totals: FlowTotals;
  monthly: MonthlyFlow[];
  expensesByCategory: CategorySlice[];
  incomeByCategory: CategorySlice[];
  banks: BankSummary[];
  bankMonths: BankMonthlyFlow[];
  topCounterparties: CounterpartyTotal[];
  uncategorized: number;
}

/** Ingresos y gastos de un banco en un mes (`YYYY-MM`). */
export interface BankMonthlyFlow {
  month: string;
  bank: string;
  income: MoneyString;
  expense: MoneyString;
  net: MoneyString;
}

/** Gasto de una categoría en un mes. */
export interface CategoryMonthlySpend {
  month: string;
  categoryId: number | null;
  name: string;
  color: string;
  total: MoneyString;
  transactions: number;
}

/** Una categoría en el último mes cerrado frente a su media reciente. */
export interface CategoryChange {
  categoryId: number | null;
  name: string;
  color: string;
  current: MoneyString;
  baseline: MoneyString;
  /** `current - baseline`: positivo es gastar más que de costumbre. */
  difference: MoneyString;
}

export interface MonthComparison {
  month: string;
  baselineMonths: string[];
  currentExpense: MoneyString;
  baselineExpense: MoneyString;
  difference: MoneyString;
  changes: CategoryChange[];
}

/** Lo que pinta la vista «Mes a mes», ya calculado por el núcleo. */
export interface MonthlyAnalysis {
  /** Todos los meses del periodo con datos, sin huecos y en orden. */
  months: string[];
  totals: FlowTotals;
  monthTotals: MonthlyFlow[];
  bankTotals: BankSummary[];
  bankMonths: BankMonthlyFlow[];
  expenseCategories: CategorySlice[];
  categoryMonths: CategoryMonthlySpend[];
  comparison: MonthComparison | null;
}

export type AmountColumns =
  | { kind: "single"; index: number }
  | { kind: "debitCredit"; debit: number; credit: number };

export interface ColumnMapping {
  bookedOn: number;
  valueOn: number | null;
  description: number;
  counterparty: number | null;
  amount: AmountColumns;
  /** Columna con la comisión que el banco cobra aparte del importe. */
  fee: number | null;
  balance: number | null;
}

export interface ParsedRow {
  line: number;
  bookedOn: IsoDate;
  valueOn: IsoDate | null;
  description: string;
  counterparty: string | null;
  amount: MoneyString;
  /** Comisión de la fila, ya descontada de `amount` si `feeApplied`. */
  fee: MoneyString | null;
  balanceAfter: MoneyString | null;
}

export interface SkippedRow {
  line: number;
  reason: string;
}

/** De dónde salieron las celdas del extracto: un CSV o una hoja de cálculo. */
export type StatementSource =
  | { kind: "csv"; delimiter: string }
  | { kind: "excel"; sheet: string };

export interface StatementPreview {
  source: StatementSource;
  headerLine: number;
  headers: string[];
  mapping: ColumnMapping;
  rows: ParsedRow[];
  skipped: SkippedRow[];
  /** Las comisiones se han descontado de los importes porque el saldo del
   * extracto solo cuadra así. */
  feeApplied: boolean;
}

export interface ImportRecord {
  id: number;
  accountId: number;
  sourceName: string;
  importedAt: string;
  importedCount: number;
  duplicateCount: number;
}

export interface ImportResult {
  import: ImportRecord;
  imported: number;
  duplicates: number;
  skipped: number;
  categorization: CategorizationSummary;
  /** `null` si la detección de traspasos está desactivada. */
  transfers: TransferDetection | null;
}

export interface WidgetPlacement {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface Widget {
  id: number;
  kind: string;
  title: string;
  config: Record<string, unknown>;
  placement: WidgetPlacement;
}

export interface NewWidget {
  kind: string;
  title: string;
  config: Record<string, unknown>;
  placement: WidgetPlacement;
}

export type AiProvider =
  | { kind: "disabled" }
  | { kind: "ollama"; endpoint: string; model: string };

export interface AssistantStatus {
  provider: AiProvider;
  enabled: boolean;
  leavesTheMachine: boolean;
  reachable: boolean;
  availableModels: string[];
  error: string | null;
}

export interface Suggestion {
  transactionId: number;
  description: string;
  categoryId: number;
  categoryName: string;
  amount: MoneyString;
  confidence: number;
  /** El modelo no lo tiene claro: hay que revisarlo antes de aceptarlo. */
  needsReview: boolean;
  /** Patrón que aprendería la regla al aceptar; identifica al grupo. */
  pattern: string;
  /** Movimientos pendientes que esta propuesta ordena de golpe. */
  transactionCount: number;
}

export interface SuggestionBatch {
  suggestions: Suggestion[];
  /** Movimientos sin categoría en toda la base. */
  pendingTransactions: number;
  /** Comercios distintos entre esos movimientos. */
  pendingGroups: number;
  /** Comercios preguntados en esta tanda; se devuelven para avanzar. */
  askedPatterns: string[];
  /** Comercios que quedan por preguntar. */
  remainingGroups: number;
  /** Comercios de los que se ha sabido algo consultando fuera. */
  brandsUsed: number;
  /** Consultas de marca que no llegaron a responder. */
  brandLookupsFailed: number;
}

export interface BrandLookupStatus {
  enabled: boolean;
  /** Marcas ya consultadas y guardadas en el equipo. */
  cachedTerms: number;
}

/** Aplicación que el usuario registró en Enable Banking. La clave no viaja. */
export interface BankSyncSettings {
  applicationId: string;
  redirectUrl: string;
  countries: string[];
  /** Falso hasta que se enlaza una cuenta propia en Enable Banking. */
  active: boolean;
  enabled: boolean;
}

export type BankConnectionState = "active" | "expiring" | "ended";

export interface BankLink {
  id: number;
  connectionId: number;
  label: string;
  currency: string;
  /** Cuenta de la app a la que van los movimientos; `null`, a ninguna. */
  accountId: number | null;
  confirmed: boolean;
  syncedThrough: IsoDate | null;
  lastSuccessAt: string | null;
  lastAttemptAt: string | null;
  /** Código del último fallo, para `bankSyncMessage`. */
  lastError: string | null;
  needsReview: boolean;
}

export interface BankConnection {
  id: number;
  bankName: string;
  country: string;
  validUntil: string;
  ended: boolean;
  state: BankConnectionState;
  links: BankLink[];
}

export interface BankSyncStatus {
  /** `null` mientras no se haya configurado: no sale nada a la red. */
  settings: BankSyncSettings | null;
  pendingBank: string | null;
  connections: BankConnection[];
}

export interface BankOption {
  name: string;
  country: string;
  maximumConsentValidity: number;
}

export interface SyncPreview {
  from: IsoDate | null;
  to: IsoDate | null;
  downloaded: number;
  alreadyThere: number;
  new: number;
  newIncome: MoneyString;
  newExpenses: MoneyString;
  sample: { bookedOn: IsoDate; description: string; amount: MoneyString }[];
  pending: number;
  foreignCurrency: number;
  unreadable: number;
  /** `null` si el banco no da el saldo de cada movimiento. */
  balanceChecked: number | null;
  balanceMismatches: number;
  newInCoveredPeriod: number;
  missingInBank: number;
  gapAfter: IsoDate | null;
}

export interface SyncReport {
  attempted: number;
  inserted: number;
  failures: { linkId: number; code: string }[];
  categorization: CategorizationSummary;
  transfers: TransferDetection | null;
}

export interface AppInfo {
  databasePath: string;
  databaseSizeBytes: number;
  schemaVersion: number;
  accounts: number;
  transactions: number;
}

/** Error tipado que devuelven los comandos del núcleo. */
export interface CommandError {
  code: string;
  message: string;
}
