import type { BankConnection, BankSyncStatus, SyncPreview } from "../types/ipc";

/**
 * Qué decirle al usuario ante cada fallo. El núcleo manda un código estable; la
 * frase dice qué ha pasado y, si depende de él, qué hacer.
 */
const MESSAGES: Record<string, string> = {
  bank_sync_not_configured: "Falta cargar tu clave de Enable Banking.",
  bank_sync_invalid_key:
    "Ese fichero no es una clave válida. Tiene que ser el .pem que se descargó al registrar la aplicación.",
  bank_sync_invalid_application_id:
    "El nombre del fichero no es el original. Devuélvele el que tenía al descargarlo: es el identificador de tu aplicación.",
  bank_sync_no_redirect_url:
    "Tu aplicación de Enable Banking no tiene ninguna dirección de vuelta que empiece por https://. Edítala y añádela.",
  bank_sync_credentials_rejected:
    "Enable Banking no reconoce la clave. Comprueba que la aplicación sigue existiendo y que el fichero es el suyo.",
  bank_sync_invalid_callback:
    "Esa dirección no es la de vuelta del banco. Copia entera la de la barra del navegador al terminar de autorizar.",
  bank_sync_state_mismatch:
    "Esa dirección es de otra autorización. Usa la de la última pestaña que se abrió, o empieza de nuevo.",
  bank_sync_authorization_denied: "La autorización se canceló en el banco. Puedes repetirla.",
  bank_sync_code_expired: "Esa autorización ya se usó o ha caducado. Empieza de nuevo.",
  bank_sync_redirect_not_allowed:
    "La dirección de vuelta ha cambiado en Enable Banking. Vuelve a cargar tu clave.",
  bank_sync_account_not_linked:
    "Enable Banking no da acceso a ninguna cuenta de ese banco. Enlázala antes en su panel, en tu aplicación.",
  bank_sync_session_ended: "El permiso del banco ha caducado. Hay que renovarlo.",
  bank_sync_rate_limited:
    "El banco no admite más consultas por ahora. Se volverá a intentar dentro de unas horas.",
  bank_sync_bank_needs_attention:
    "El banco pide que confirmes algo. Entra en su web o su app y vuelve a intentarlo.",
  bank_sync_bank_unavailable:
    "El banco no responde bien ahora mismo. Se volverá a intentar dentro de unas horas.",
  bank_sync_period_not_available: "El banco no ofrece movimientos de ese periodo.",
  bank_sync_unreachable: "No se ha podido conectar con Enable Banking. Comprueba tu conexión.",
  bank_sync_malformed_answer:
    "Ha llegado una respuesta que no se entiende. No se ha guardado nada.",
  bank_sync_refused: "Enable Banking ha rechazado la petición. No se ha guardado nada.",
  bank_sync_needs_review: "Revisa la descarga de esta cuenta antes de guardarla.",
  bank_sync_running: "Ya hay una descarga en marcha. Espera a que termine.",
  browser_failed: "No se ha podido abrir el navegador.",
};

export function bankSyncMessage(code: string): string | null {
  return MESSAGES[code] ?? null;
}

export function daysUntil(instant: string, now = new Date()): number {
  return Math.max(0, Math.ceil((new Date(instant).getTime() - now.getTime()) / 86_400_000));
}

export function days(count: number): string {
  return count === 1 ? "1 día" : `${count} días`;
}

/** Avisos de una conexión, del más grave al menos. */
function connectionWarning(connection: BankConnection, now: Date): string | null {
  const inUse = connection.links.filter((link) => link.accountId !== null);
  if (inUse.length === 0) return null;

  if (connection.state === "ended") {
    return `${connection.bankName}: el permiso ha caducado y no se descargan movimientos.`;
  }
  const failed = inUse.find((link) => link.lastError !== null);
  if (failed?.lastError) {
    return `${connection.bankName}: ${bankSyncMessage(failed.lastError) ?? "la última descarga falló."}`;
  }
  if (inUse.some((link) => link.needsReview)) {
    return `${connection.bankName}: hay una descarga por revisar.`;
  }
  if (connection.state === "expiring") {
    return `${connection.bankName}: el permiso caduca en ${days(daysUntil(connection.validUntil, now))}.`;
  }
  return null;
}

export function syncWarnings(status: BankSyncStatus, now = new Date()): string[] {
  // Con la sincronización en pausa, que un banco no descargue es lo esperado.
  if (!status.settings?.enabled) return [];
  return status.connections
    .map((connection) => connectionWarning(connection, now))
    .filter((warning): warning is string => warning !== null);
}

/** Lo que no cuadra en una descarga. Vacío significa que todo encaja. */
export function previewConcerns(preview: SyncPreview, formatDate: (date: string) => string): string[] {
  const concerns: string[] = [];
  if (preview.balanceMismatches > 0) {
    concerns.push(
      `${preview.balanceMismatches} de ${preview.balanceChecked ?? 0} movimientos no cuadran con el saldo que da el banco.`,
    );
  }
  if (preview.gapAfter) {
    concerns.push(
      `Lo que da el banco no llega hasta tu último movimiento importado (${formatDate(preview.gapAfter)}): faltaría lo de en medio. Importa antes un extracto de esos días.`,
    );
  }
  if (preview.newInCoveredPeriod > 0) {
    concerns.push(
      `${preview.newInCoveredPeriod} de los nuevos son de fechas que ya habías importado. Mira que no estén repetidos.`,
    );
  }
  if (preview.missingInBank > 0) {
    concerns.push(
      `${preview.missingInBank} movimientos que ya tenías no aparecen en lo que da el banco. ¿Es la cuenta correcta?`,
    );
  }
  if (preview.unreadable > 0) {
    concerns.push(`${preview.unreadable} movimientos no se han podido leer y no entrarían.`);
  }
  return concerns;
}
