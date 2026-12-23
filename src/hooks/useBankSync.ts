import { useCallback, useEffect, useState } from "react";

import { syncWarnings } from "../lib/bankSync";
import { api, errorMessage, isCommandError } from "../lib/ipc";
import { useAsync } from "./useAsync";

/** Cada cuánto se pregunta si toca. El núcleo decide: una descarga al día. */
const CHECK_EVERY_MS = 60 * 60 * 1000;

/**
 * Sincronización automática: al abrir la app y, si se queda abierta, cada hora
 * se comprueba si ya toca la del día.
 */
export function useBankSync(dataVersion: number, onSynced: () => void) {
  const [inserted, setInserted] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [attempts, setAttempts] = useState(0);
  const status = useAsync(() => api.bankSyncStatus(), [dataVersion, attempts]);

  useEffect(() => {
    let active = true;

    const check = async () => {
      try {
        const report = await api.syncBanks(true);
        if (!active || report.attempted === 0) return;
        setError(null);
        setAttempts((count) => count + 1);
        if (report.inserted > 0) {
          setInserted((count) => count + report.inserted);
          onSynced();
        }
      } catch (syncError) {
        // Otra descarga en marcha no es un fallo: esa hará el trabajo.
        if (isCommandError(syncError) && syncError.code === "bank_sync_running") return;
        if (active) setError(errorMessage(syncError));
      }
    };

    void check();
    const timer = setInterval(() => void check(), CHECK_EVERY_MS);
    return () => {
      active = false;
      clearInterval(timer);
    };
  }, [onSynced]);

  const dismiss = useCallback(() => setInserted(0), []);
  const warnings = status.data ? syncWarnings(status.data) : [];

  return { inserted, dismiss, warnings: error ? [error, ...warnings] : warnings };
}
