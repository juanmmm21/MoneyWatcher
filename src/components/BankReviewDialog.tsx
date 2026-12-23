import { useState } from "react";

import { useAsync } from "../hooks/useAsync";
import { previewConcerns } from "../lib/bankSync";
import { api, errorMessage } from "../lib/ipc";
import { formatDate, formatMoney, isNegative } from "../lib/money";
import type { BankLink, SyncPreview, SyncReport } from "../types/ipc";

interface BankReviewDialogProps {
  link: BankLink;
  bankName: string;
  onClose: () => void;
  onConfirmed: (report: SyncReport) => void;
}

/**
 * Primera descarga de una cuenta: se enseña lo que entraría y si cuadra, y solo
 * se guarda si el usuario lo acepta. Es el mismo trato que recibe un extracto.
 */
export function BankReviewDialog({ link, bankName, onClose, onConfirmed }: BankReviewDialogProps) {
  const preview = useAsync<SyncPreview>(() => api.previewBankLink(link.id), [link.id]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const confirm = async () => {
    setBusy(true);
    setError(null);
    try {
      onConfirmed(await api.confirmBankLink(link.id));
    } catch (confirmError) {
      setError(errorMessage(confirmError));
      setBusy(false);
    }
  };

  const data = preview.data;
  const concerns = data ? previewConcerns(data, formatDate) : [];

  return (
    <div className="dialog-backdrop" role="dialog" aria-modal="true">
      <div className="dialog">
        <div className="dialog__header">
          <h2 className="dialog__title">
            {bankName} · {link.label}
          </h2>
          <span className="small muted">Todavía no se ha guardado nada.</span>
        </div>

        <div className="dialog__body stack">
          {error ? <div className="banner banner--error">{error}</div> : null}
          {preview.error ? <div className="banner banner--error">{preview.error}</div> : null}
          {preview.loading ? (
            <span className="small muted">Descargando del banco. Puede tardar un minuto…</span>
          ) : null}

          {data ? (
            <>
              {concerns.length > 0 ? (
                concerns.map((concern) => (
                  <div key={concern} className="banner banner--warning banner--prose">
                    {concern}
                  </div>
                ))
              ) : (
                <div className="banner">
                  {data.balanceChecked !== null
                    ? `Cuadra al céntimo con el saldo del banco en ${data.balanceChecked} comprobaciones.`
                    : "Nada fuera de sitio. Este banco no da el saldo de cada movimiento, así que compara tú los totales con su app."}
                </div>
              )}

              <ul className="small" style={{ margin: 0, paddingLeft: 18, lineHeight: 1.7 }}>
                <li>
                  {data.downloaded} movimientos en el banco
                  {data.from && data.to
                    ? `, del ${formatDate(data.from)} al ${formatDate(data.to)}`
                    : ""}
                  .
                </li>
                <li>{data.alreadyThere} ya los tenías y no se repiten.</li>
                <li>
                  <strong>{data.new} nuevos</strong>: {formatMoney(data.newIncome)} de ingresos y{" "}
                  {formatMoney(data.newExpenses)} de gastos.
                </li>
                {data.pending > 0 ? (
                  <li>{data.pending} pendientes, que entrarán cuando el banco los confirme.</li>
                ) : null}
                {data.foreignCurrency > 0 ? (
                  <li>{data.foreignCurrency} en otra divisa, que no se guardan.</li>
                ) : null}
              </ul>

              {data.sample.length > 0 ? (
                <table className="table">
                  <thead>
                    <tr>
                      <th style={{ width: 110 }}>Fecha</th>
                      <th>Nuevos más recientes</th>
                      <th className="table__amount" style={{ width: 120 }}>
                        Importe
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.sample.map((row, index) => (
                      <tr key={index}>
                        <td className="tabular small">{formatDate(row.bookedOn)}</td>
                        <td>{row.description}</td>
                        <td
                          className={`table__amount tabular ${
                            isNegative(row.amount) ? "amount--expense" : "amount--income"
                          }`}
                        >
                          {formatMoney(row.amount)}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              ) : null}
            </>
          ) : null}
        </div>

        <div className="dialog__footer">
          <button type="button" className="button button--ghost" disabled={busy} onClick={onClose}>
            Ahora no
          </button>
          <button
            type="button"
            className="button button--primary"
            disabled={busy || !data}
            onClick={() => void confirm()}
          >
            {busy ? "Guardando…" : "Guardar y descargar cada día"}
          </button>
        </div>
      </div>
    </div>
  );
}
