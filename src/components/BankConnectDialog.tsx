import { useState } from "react";

import { useAsync } from "../hooks/useAsync";
import { api, errorMessage } from "../lib/ipc";
import type { BankOption } from "../types/ipc";

interface BankConnectDialogProps {
  countries: string[];
  /** Banco con la autorización a medias: se retoma en el último paso. */
  pendingBank: string | null;
  onClose: () => void;
  onConnected: () => void;
}

const DEFAULT_COUNTRY = "ES";
const countryNames = new Intl.DisplayNames(["es"], { type: "region" });

/** Elegir banco, autorizar en el navegador y pegar la dirección de vuelta. */
export function BankConnectDialog({
  countries,
  pendingBank,
  onClose,
  onConnected,
}: BankConnectDialogProps) {
  const [country, setCountry] = useState(
    countries.includes(DEFAULT_COUNTRY) ? DEFAULT_COUNTRY : (countries[0] ?? DEFAULT_COUNTRY),
  );
  const [search, setSearch] = useState("");
  const [authorizing, setAuthorizing] = useState(pendingBank);
  const [address, setAddress] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const banks = useAsync<BankOption[]>(
    () => (authorizing ? Promise.resolve([]) : api.listSyncBanks(country)),
    [country, authorizing === null],
  );
  const wanted = search.trim().toLowerCase();
  const visible = (banks.data ?? []).filter((bank) => bank.name.toLowerCase().includes(wanted));

  const attempt = async (action: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (actionError) {
      setError(errorMessage(actionError));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="dialog-backdrop" role="dialog" aria-modal="true">
      <div className="dialog" style={{ width: "min(560px, 100%)" }}>
        <div className="dialog__header">
          <h2 className="dialog__title">
            {authorizing ? `Autorizar ${authorizing}` : "Conectar un banco"}
          </h2>
        </div>

        <div className="dialog__body stack">
          {error ? <div className="banner banner--error">{error}</div> : null}

          {authorizing ? (
            <>
              <ol className="small" style={{ margin: 0, paddingLeft: 18, lineHeight: 1.7 }}>
                <li>
                  Se ha abierto tu navegador. Entra en tu banco <strong>allí</strong> y autoriza el
                  acceso.
                </li>
                <li>
                  Al terminar, el navegador dirá que <strong>no puede abrir la página</strong>. Es lo
                  esperado.
                </li>
                <li>Copia entera la dirección de la barra de arriba y pégala aquí.</li>
              </ol>
              <label className="field">
                Dirección de la barra del navegador
                <input
                  className="input"
                  value={address}
                  placeholder="https://localhost/moneywatcher?state=…&code=…"
                  spellCheck={false}
                  autoComplete="off"
                  onChange={(event) => setAddress(event.target.value)}
                />
              </label>
              <span className="small muted">
                No se la mandes a nadie: con ella se completa el permiso de tu cuenta.
              </span>
            </>
          ) : (
            <>
              <div className="row row--wrap">
                <label className="field" style={{ width: 180 }}>
                  País
                  <select
                    className="select"
                    value={country}
                    disabled={busy}
                    onChange={(event) => setCountry(event.target.value)}
                  >
                    {countries.map((code) => (
                      <option key={code} value={code}>
                        {countryNames.of(code) ?? code}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="field" style={{ flex: 1, minWidth: 200 }}>
                  Banco
                  <input
                    className="input"
                    value={search}
                    placeholder="Buscar"
                    onChange={(event) => setSearch(event.target.value)}
                  />
                </label>
              </div>
              {banks.error ? <div className="banner banner--error">{banks.error}</div> : null}
              {banks.loading ? <span className="small muted">Cargando bancos…</span> : null}
              {banks.data ? (
                <div className="bank-list">
                  {visible.map((bank) => (
                    <button
                      key={bank.name}
                      type="button"
                      className="button button--ghost"
                      disabled={busy}
                      onClick={() =>
                        void attempt(async () => {
                          await api.startBankAuthorization(bank);
                          setAuthorizing(bank.name);
                        })
                      }
                    >
                      {bank.name}
                    </button>
                  ))}
                  {visible.length === 0 ? (
                    <span className="small muted">
                      No está en este país. Los bancos solo por internet pueden figurar en el suyo
                      de origen.
                    </span>
                  ) : null}
                </div>
              ) : null}
            </>
          )}
        </div>

        <div className="dialog__footer">
          {authorizing ? (
            <button
              type="button"
              className="button button--ghost"
              disabled={busy}
              onClick={() =>
                void attempt(async () => {
                  await api.cancelBankAuthorization();
                  setAuthorizing(null);
                  setAddress("");
                })
              }
            >
              Empezar de nuevo
            </button>
          ) : null}
          <button type="button" className="button button--ghost" disabled={busy} onClick={onClose}>
            Cerrar
          </button>
          {authorizing ? (
            <button
              type="button"
              className="button button--primary"
              disabled={busy || address.trim() === ""}
              onClick={() =>
                void attempt(async () => {
                  await api.completeBankAuthorization(address);
                  onConnected();
                })
              }
            >
              {busy ? "Comprobando…" : "Terminar"}
            </button>
          ) : null}
        </div>
      </div>
    </div>
  );
}
