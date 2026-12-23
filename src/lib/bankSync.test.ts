import { describe, expect, it } from "vitest";

import type { BankConnection, BankLink, BankSyncStatus, SyncPreview } from "../types/ipc";
import { bankSyncMessage, previewConcerns, syncWarnings } from "./bankSync";

const NOW = new Date("2026-03-01T12:00:00Z");

const link: BankLink = {
  id: 1,
  connectionId: 1,
  label: "Cuenta ·1234",
  currency: "EUR",
  accountId: 1,
  confirmed: true,
  syncedThrough: "2026-03-01",
  lastSuccessAt: null,
  lastAttemptAt: null,
  lastError: null,
  needsReview: false,
};

function status(connection: Partial<BankConnection>, enabled = true): BankSyncStatus {
  return {
    settings: {
      applicationId: "x",
      redirectUrl: "https://localhost/",
      countries: ["ES"],
      active: true,
      enabled,
    },
    pendingBank: null,
    connections: [
      {
        id: 1,
        bankName: "Banco Ejemplo",
        country: "ES",
        validUntil: "2026-03-06T12:00:00Z",
        ended: false,
        state: "active",
        links: [link],
        ...connection,
      },
    ],
  };
}

const clean: SyncPreview = {
  from: "2026-01-01",
  to: "2026-03-01",
  downloaded: 10,
  alreadyThere: 8,
  new: 2,
  newIncome: "0.00",
  newExpenses: "-5.00",
  sample: [],
  pending: 1,
  foreignCurrency: 0,
  unreadable: 0,
  balanceChecked: 9,
  balanceMismatches: 0,
  newInCoveredPeriod: 0,
  missingInBank: 0,
  gapAfter: null,
};

describe("avisos de sincronización", () => {
  it("calla cuando todo va bien o está en pausa", () => {
    expect(syncWarnings(status({}), NOW)).toEqual([]);
    expect(syncWarnings(status({ state: "ended" }, false), NOW)).toEqual([]);
    expect(syncWarnings({ settings: null, pendingBank: null, connections: [] }, NOW)).toEqual([]);
  });

  it("avisa antes de que caduque el permiso y cuando ya ha caducado", () => {
    expect(syncWarnings(status({ state: "expiring" }), NOW)[0]).toContain("caduca en 5 días");
    expect(syncWarnings(status({ state: "ended" }), NOW)[0]).toContain("ha caducado");
  });

  it("explica el fallo de un banco", () => {
    const failed = { ...link, lastError: "bank_sync_rate_limited" };
    expect(syncWarnings(status({ links: [failed] }), NOW)[0]).toContain("no admite más consultas");
  });

  it("no molesta con cuentas que el usuario no descarga", () => {
    const ignored = { ...link, accountId: null, needsReview: true };
    expect(syncWarnings(status({ state: "ended", links: [ignored] }), NOW)).toEqual([]);
  });
});

describe("revisión de la primera descarga", () => {
  it("no pone pegas si todo cuadra", () => {
    expect(previewConcerns(clean, String)).toEqual([]);
  });

  it("señala cada cosa que no cuadra", () => {
    const concerns = previewConcerns(
      {
        ...clean,
        balanceMismatches: 1,
        gapAfter: "2025-12-01",
        newInCoveredPeriod: 2,
        missingInBank: 3,
        unreadable: 4,
      },
      String,
    );
    expect(concerns).toHaveLength(5);
  });
});

it("deja pasar los errores que no son de la sincronización", () => {
  expect(bankSyncMessage("database_error")).toBeNull();
});
