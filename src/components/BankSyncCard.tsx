import { open } from "@tauri-apps/plugin-dialog";
import { useCallback, useState } from "react";

import { useAsync } from "../hooks/useAsync";
import { bankSyncMessage, days, daysUntil } from "../lib/bankSync";
import { api, errorMessage } from "../lib/ipc";
import { formatDate } from "../lib/money";
import type { Account, BankConnection, BankLink, BankSyncStatus } from "../types/ipc";
import { AccountDialog } from "./AccountDialog";
import { BankConnectDialog } from "./BankConnectDialog";
import { BankReviewDialog } from "./BankReviewDialog";

/** Dirección de vuelta propuesta. No hay nada escuchando ahí, y es a propósito:
 * el código del banco no sale del navegador del usuario. */
const SUGGESTED_REDIRECT = "https://localhost/moneywatcher";

/** El alta exige una dirección de privacidad y otra de condiciones. */
const PRIVACY_PAGE = "https://github.com/juanmmm21/MoneyWatcher/blob/main/docs/privacy.md";

const NEW_ACCOUNT = "new";

interface BankSyncCardProps {
  accounts: Account[];
  dataVersion: number;
  onAccountsChanged: () => void;
  onDataChanged: () => void;
}

export function BankSyncCard({
  accounts,
  dataVersion,
  onAccountsChanged,
  onDataChanged,
}: BankSyncCardProps) {
  const status = useAsync<BankSyncStatus>(() => api.bankSyncStatus(), [dataVersion]);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [connecting, setConnecting] = useState(false);
  const [reviewing, setReviewing] = useState<{ link: BankLink; bankName: string } | null>(null);
  const [creatingFor, setCreatingFor] = useState<BankLink | null>(null);
  // Desconectar y olvidar piden una segunda pulsación, como deshacer una importación.
  const [confirming, setConfirming] = useState<number | "all" | null>(null);

  const { reload } = status;
  const run = useCallback(
    async (label: string, action: () => Promise<string | null | void>) => {
      setBusy(label);
      setError(null);
      setNotice(null);
      setConfirming(null);
      try {
        setNotice((await action()) ?? null);
      } catch (actionError) {
        setError(errorMessage(actionError));
      } finally {
        setBusy(null);
        reload();
      }
    },
    [reload],
  );

  const chooseKey = async () => {
    const selected = await open({
      multiple: false,
      filters: [{ name: "Clave de Enable Banking", extensions: ["pem"] }],
    });
    if (typeof selected !== "string") return;
    await run("key", async () => {
      await api.configureBankSync(selected);
      return "Clave guardada en este equipo. Ya puedes borrar el fichero de Descargas.";
    });
  };

  const assign = (link: BankLink, value: string) => {
    if (value === NEW_ACCOUNT) {
      setCreatingFor(link);
      return;
    }
    void run("assign", async () => {
      await api.assignBankLink(link.id, value === "" ? null : Number(value));
    });
  };

  const syncNow = () =>
    run("sync", async () => {
      const report = await api.syncBanks(false);
      onDataChanged();
      if (report.attempted === 0) return "No hay ninguna cuenta lista para descargar.";
      if (report.failures.length === report.attempted) return null;
      return report.inserted > 0
        ? `${report.inserted} movimientos nuevos.`
        : "Sin movimientos nuevos.";
    });

  const settings = status.data?.settings ?? null;
  const connections = status.data?.connections ?? [];
  const revokedNotice = (revoked: boolean) =>
    revoked
      ? "Permiso retirado. Tus movimientos siguen aquí."
      : "Desconectado, pero no se ha podido retirar el permiso. Retíralo en la web de tu banco o espera a que caduque.";

  return (
    <div className="card">
      <div className="card__header">
        <h3 className="card__title">Bancos conectados</h3>
        {status.data ? (
          <span className="badge">
            <span
              className="badge__dot"
              style={{
                background: !settings
                  ? "var(--text-faint)"
                  : settings.enabled && settings.active
                    ? "var(--income)"
                    : "var(--warning)",
              }}
            />
            {!settings
              ? "desactivado"
              : !settings.active
                ? "sin activar"
                : settings.enabled
                  ? "una vez al día"
                  : "en pausa"}
          </span>
        ) : null}
      </div>

      <div className="card__body stack">
        <p className="small muted" style={{ margin: 0 }}>
          Opcional. Descarga los movimientos nuevos de tus bancos sin importar extractos. Se hace
          una vez al día, al abrir MoneyWatcher o mientras está abierto; si pasas días sin abrirlo,
          al volver se pone al día. Es de solo lectura: no puede mover dinero ni ve tus claves.
        </p>

        {error ? <div className="banner banner--error">{error}</div> : null}
        {status.error ? <div className="banner banner--error">{status.error}</div> : null}
        {notice ? <div className="banner">{notice}</div> : null}

        {status.data && !settings ? (
          <>
            <div className="banner banner--warning banner--prose">
              Con esto activado, tus movimientos pasan por <strong>Enable Banking</strong>, una
              empresa finlandesa autorizada para leer cuentas bancarias, antes de llegar a este
              equipo. Es quien habla con tu banco. Si no lo configuras, no sale nada de aquí.
            </div>
            <ol className="small" style={{ margin: 0, paddingLeft: 18, lineHeight: 1.7 }}>
              <li>
                Entra en <strong>enablebanking.com/sign-in</strong> con tu correo.
              </li>
              <li>
                En «API applications», registra una aplicación de tipo <strong>Production</strong> y
                deja que el navegador genere la clave. Como dirección de vuelta (redirect URL) pon{" "}
                <code>{SUGGESTED_REDIRECT}</code>, y como páginas de privacidad y condiciones{" "}
                <code>{PRIVACY_PAGE}</code>.
              </li>
              <li>
                En esa aplicación, pulsa «Activate by linking accounts» y enlaza las cuentas que
                quieras descargar.
              </li>
              <li>Vuelve aquí y elige el fichero .pem que se descargó.</li>
            </ol>
            <div className="row">
              <button
                type="button"
                className="button button--primary"
                disabled={busy !== null}
                onClick={() => void chooseKey()}
              >
                {busy === "key" ? "Comprobando…" : "Elegir mi clave…"}
              </button>
            </div>
          </>
        ) : null}

        {settings && !settings.active ? (
          <>
            <div className="banner banner--warning banner--prose">
              Tu aplicación aún no está activa. En Enable Banking, pulsa «Activate by linking
              accounts» y enlaza al menos una cuenta.
            </div>
            <div className="row">
              <button
                type="button"
                className="button button--primary"
                disabled={busy !== null}
                onClick={() => void run("refresh", async () => void (await api.refreshBankSync()))}
              >
                {busy === "refresh" ? "Comprobando…" : "Ya la he enlazado"}
              </button>
            </div>
          </>
        ) : null}

        {status.data?.pendingBank && !connecting ? (
          <div className="banner">
            <span>Tienes a medias la autorización de {status.data.pendingBank}.</span>
            <span className="topbar__spacer" />
            <button type="button" className="button" onClick={() => setConnecting(true)}>
              Continuar
            </button>
          </div>
        ) : null}

        {connections.map((connection) => (
          <ConnectionTable
            key={connection.id}
            connection={connection}
            accounts={accounts}
            busy={busy !== null}
            confirming={confirming === connection.id}
            onAssign={assign}
            onReview={(link) => setReviewing({ link, bankName: connection.bankName })}
            onAskDisconnect={(asking) => setConfirming(asking ? connection.id : null)}
            onDisconnect={() =>
              void run("disconnect", async () =>
                revokedNotice(await api.disconnectBank(connection.id)),
              )
            }
          />
        ))}

        {settings?.active ? (
          <div className="row row--wrap">
            <button
              type="button"
              className="button button--primary"
              disabled={busy !== null}
              onClick={() => setConnecting(true)}
            >
              Conectar o renovar un banco
            </button>
            {connections.length > 0 ? (
              <>
                <button
                  type="button"
                  className="button"
                  disabled={busy !== null}
                  onClick={() => void syncNow()}
                >
                  {busy === "sync" ? "Descargando…" : "Descargar ahora"}
                </button>
                <button
                  type="button"
                  className="button button--ghost"
                  disabled={busy !== null}
                  onClick={() =>
                    void run(
                      "pause",
                      async () => void (await api.setBankSyncEnabled(!settings.enabled)),
                    )
                  }
                >
                  {settings.enabled ? "Pausar" : "Reanudar"}
                </button>
              </>
            ) : null}
          </div>
        ) : null}

        {settings ? (
          <div className="row row--wrap">
            <button
              type="button"
              className="button button--ghost"
              disabled={busy !== null}
              onClick={() => void chooseKey()}
            >
              Cambiar la clave
            </button>
            <button
              type="button"
              className="button button--ghost button--danger"
              disabled={busy !== null}
              onClick={() =>
                confirming === "all"
                  ? void run("forget", async () => revokedNotice(await api.forgetBankSync()))
                  : setConfirming("all")
              }
            >
              {confirming === "all" ? "Sí, olvidar clave y bancos" : "Olvidar clave y bancos"}
            </button>
            {confirming === "all" ? (
              <button
                type="button"
                className="button button--ghost"
                onClick={() => setConfirming(null)}
              >
                Cancelar
              </button>
            ) : null}
          </div>
        ) : null}
      </div>

      {connecting && settings ? (
        <BankConnectDialog
          countries={settings.countries}
          pendingBank={status.data?.pendingBank ?? null}
          onClose={() => {
            setConnecting(false);
            reload();
          }}
          onConnected={() => {
            setConnecting(false);
            setNotice("Banco conectado. Elige a qué cuenta va cada una y revisa la primera descarga.");
            reload();
          }}
        />
      ) : null}

      {reviewing ? (
        <BankReviewDialog
          link={reviewing.link}
          bankName={reviewing.bankName}
          onClose={() => {
            setReviewing(null);
            reload();
          }}
          onConfirmed={(report) => {
            setReviewing(null);
            setNotice(
              `${report.inserted} movimientos guardados. Desde ahora esta cuenta se descarga sola.`,
            );
            onAccountsChanged();
            onDataChanged();
          }}
        />
      ) : null}

      {creatingFor ? (
        <AccountDialog
          onClose={() => setCreatingFor(null)}
          onCreated={(account) => {
            const link = creatingFor;
            setCreatingFor(null);
            onAccountsChanged();
            void run("assign", async () => {
              await api.assignBankLink(link.id, account.id);
            });
          }}
        />
      ) : null}
    </div>
  );
}

interface ConnectionTableProps {
  connection: BankConnection;
  accounts: Account[];
  busy: boolean;
  confirming: boolean;
  onAssign: (link: BankLink, value: string) => void;
  onReview: (link: BankLink) => void;
  onAskDisconnect: (asking: boolean) => void;
  onDisconnect: () => void;
}

function linkState(link: BankLink): string {
  if (link.currency !== "EUR" && link.currency !== "XXX") return "En otra divisa: no se descarga.";
  if (link.accountId === null) return "No se descarga.";
  if (link.lastError) return bankSyncMessage(link.lastError) ?? "La última descarga falló.";
  if (link.needsReview) return "Falta revisar la descarga.";
  return link.lastSuccessAt
    ? `Al día: ${new Date(link.lastSuccessAt).toLocaleString("es-ES", { dateStyle: "short", timeStyle: "short" })}`
    : "";
}

function ConnectionTable({
  connection,
  accounts,
  busy,
  confirming,
  onAssign,
  onReview,
  onAskDisconnect,
  onDisconnect,
}: ConnectionTableProps) {
  const ended = connection.state === "ended";
  const remaining = daysUntil(connection.validUntil);

  return (
    <div className="bank-connection">
      <div className="row row--wrap">
        <strong>{connection.bankName}</strong>
        <span className="small muted">
          {ended
            ? "Permiso caducado. Pulsa «Conectar o renovar un banco» y elígelo de nuevo."
            : connection.state === "expiring"
              ? `Caduca en ${days(remaining)}. Renuévalo para que no se corte.`
              : `Permiso hasta el ${formatDate(connection.validUntil.slice(0, 10))}`}
        </span>
        <span className="topbar__spacer" />
        {confirming ? (
          <>
            <button
              type="button"
              className="button button--ghost button--danger"
              disabled={busy}
              onClick={onDisconnect}
            >
              Sí, desconectar
            </button>
            <button
              type="button"
              className="button button--ghost"
              onClick={() => onAskDisconnect(false)}
            >
              Cancelar
            </button>
          </>
        ) : (
          <button
            type="button"
            className="button button--ghost"
            disabled={busy}
            onClick={() => onAskDisconnect(true)}
          >
            Desconectar
          </button>
        )}
      </div>

      <table className="table">
        <thead>
          <tr>
            <th>Cuenta del banco</th>
            <th style={{ width: 240 }}>Va a</th>
            <th style={{ width: 150 }} />
          </tr>
        </thead>
        <tbody>
          {connection.links.map((link) => {
            const usable = link.currency === "EUR" || link.currency === "XXX";
            const takenElsewhere = (account: Account) =>
              account.id !== link.accountId &&
              connection.links.some((other) => other.accountId === account.id);
            return (
              <tr key={link.id}>
                <td>
                  <div>{link.label}</div>
                  <div className="small muted">{linkState(link)}</div>
                </td>
                <td>
                  <select
                    className="select"
                    aria-label={`Cuenta de destino de ${link.label}`}
                    value={link.accountId ?? ""}
                    disabled={busy || !usable}
                    onChange={(event) => onAssign(link, event.target.value)}
                  >
                    <option value="">No descargar</option>
                    {accounts.map((account) => (
                      <option key={account.id} value={account.id} disabled={takenElsewhere(account)}>
                        {account.bank} · {account.name}
                      </option>
                    ))}
                    <option value={NEW_ACCOUNT}>+ Cuenta nueva…</option>
                  </select>
                </td>
                <td>
                  {link.accountId !== null && link.needsReview && !ended ? (
                    <button
                      type="button"
                      className="button"
                      disabled={busy}
                      onClick={() => onReview(link)}
                    >
                      Revisar
                    </button>
                  ) : null}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
