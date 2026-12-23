//! Decide qué apuntes son nuevos y cuáles ya están en la app.
//!
//! El mismo movimiento puede llegar por dos caminos —el extracto y el banco—
//! con conceptos distintos y hasta con fechas distintas, y hay bancos que al
//! cabo de unos días le cambian el identificador. Así que la referencia sirve
//! para reconocer deprisa lo ya visto, pero no para decidir que algo es nuevo:
//! eso solo se afirma cuando no queda ningún movimiento igual sin dueño.
//!
//! La regla que lo sostiene es que **cada movimiento de la app responde como
//! mucho por un apunte**. Dos cafés de 1,20 € el mismo día son dos apuntes, y
//! si en la app solo hay uno, el segundo entra.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;

use crate::domain::{Money, TransactionId};

/// Días que pueden separar la fecha del extracto y la que da la API para el
/// mismo movimiento (la compra del viernes que se asienta el lunes).
pub const DATE_TOLERANCE_DAYS: i64 = 3;

/// Movimiento que llega, del banco o de un extracto.
#[derive(Debug, Clone)]
pub struct IncomingMovement {
    /// Identidad del apunte en el banco. Vacía si viene de un extracto.
    pub key: String,
    pub booked_on: NaiveDate,
    /// Otras fechas del mismo movimiento (valor, compra).
    pub other_dates: Vec<NaiveDate>,
    pub amount: Money,
    /// Concepto ya normalizado.
    pub description: String,
}

/// Movimiento que ya está en la app.
#[derive(Debug, Clone)]
pub struct LocalMovement {
    pub id: TransactionId,
    pub booked_on: NaiveDate,
    pub value_on: Option<NaiveDate>,
    pub amount: Money,
    pub description: String,
    /// Ya responde por algún apunte del banco de una descarga anterior.
    pub linked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Visto en una descarga anterior. `None` si el usuario borró el movimiento:
    /// no se le devuelve lo que quitó a propósito.
    Known(Option<TransactionId>),
    /// Es un movimiento que ya estaba, llegado por otro camino.
    Matched(TransactionId),
    New,
    /// Cae en el borde del periodo pedido, donde no se puede saber si falta o
    /// si está fechado un día antes. No se inserta.
    Edge,
}

type Criterion = fn(&IncomingMovement, &LocalMovement) -> bool;

/// De más a menos seguro. Cada criterio se pasa por **todos** los apuntes antes
/// de probar el siguiente: así una coincidencia aproximada nunca le quita el
/// movimiento a otra exacta.
const CRITERIA: &[Criterion] = &[
    |incoming, local| {
        incoming.booked_on == local.booked_on && incoming.description == local.description
    },
    |incoming, local| incoming.booked_on == local.booked_on,
    |incoming, local| incoming.description == local.description && gap(incoming, local).is_some(),
    // Desde aquí el parecido es solo de importe y fecha aproximada. Un
    // movimiento que ya respondió por otro apunte no vale: lo más probable es
    // que este sea una compra nueva por el mismo importe.
    |incoming, local| {
        !local.linked
            && (local
                .value_on
                .is_some_and(|date| date == incoming.booked_on)
                || incoming.other_dates.contains(&local.booked_on))
            && gap(incoming, local).is_some()
    },
    |incoming, local| !local.linked && gap(incoming, local).is_some(),
];

fn gap(incoming: &IncomingMovement, local: &LocalMovement) -> Option<i64> {
    let days = (incoming.booked_on - local.booked_on).num_days().abs();
    (days <= DATE_TOLERANCE_DAYS).then_some(days)
}

/// Clasifica cada apunte, en el mismo orden en que llegan.
///
/// `known` son los apuntes ya vistos. `insert_from` es la primera fecha en la
/// que se admiten movimientos nuevos; lo anterior solo sirve para reconocer.
pub fn reconcile(
    incoming: &[IncomingMovement],
    locals: &[LocalMovement],
    known: &HashMap<String, Option<TransactionId>>,
    insert_from: Option<NaiveDate>,
) -> Vec<Decision> {
    let mut decisions: Vec<Option<Decision>> = vec![None; incoming.len()];
    let mut claimed: HashSet<TransactionId> = HashSet::new();

    for (index, movement) in incoming.iter().enumerate() {
        if let Some(transaction) = known.get(&movement.key) {
            decisions[index] = Some(Decision::Known(*transaction));
            claimed.extend(transaction);
        }
    }

    let mut by_amount: HashMap<Money, Vec<&LocalMovement>> = HashMap::new();
    for local in locals {
        by_amount.entry(local.amount).or_default().push(local);
    }

    // De antiguo a reciente: el resultado no depende del orden del banco.
    let mut order: Vec<usize> = (0..incoming.len()).collect();
    order.sort_by_key(|index| incoming[*index].booked_on);

    for criterion in CRITERIA {
        for &index in &order {
            if decisions[index].is_some() {
                continue;
            }
            let movement = &incoming[index];
            let best = by_amount
                .get(&movement.amount)
                .into_iter()
                .flatten()
                .filter(|local| !claimed.contains(&local.id) && criterion(movement, local))
                .min_by_key(|local| {
                    (
                        (movement.booked_on - local.booked_on).num_days().abs(),
                        local.id,
                    )
                });
            if let Some(local) = best {
                claimed.insert(local.id);
                decisions[index] = Some(Decision::Matched(local.id));
            }
        }
    }

    decisions
        .into_iter()
        .zip(incoming)
        .map(|(decision, movement)| match decision {
            Some(decision) => decision,
            None if insert_from.is_some_and(|from| movement.booked_on < from) => Decision::Edge,
            None => Decision::New,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 3, day).unwrap()
    }

    fn bank(key: &str, day: u32, minor: i64, description: &str) -> IncomingMovement {
        IncomingMovement {
            key: key.into(),
            booked_on: date(day),
            other_dates: Vec::new(),
            amount: Money::from_minor_units(minor),
            description: description.into(),
        }
    }

    fn local(id: i64, day: u32, minor: i64, description: &str) -> LocalMovement {
        LocalMovement {
            id: TransactionId(id),
            booked_on: date(day),
            value_on: None,
            amount: Money::from_minor_units(minor),
            description: description.into(),
            linked: false,
        }
    }

    fn run(incoming: &[IncomingMovement], locals: &[LocalMovement]) -> Vec<Decision> {
        reconcile(incoming, locals, &HashMap::new(), None)
    }

    #[test]
    fn recognises_a_statement_movement_with_another_wording() {
        let decisions = run(
            &[bank("a", 5, -4_512, "tienda norte valencia")],
            &[local(1, 5, -4_512, "compra tarj 1234 tienda norte")],
        );
        assert_eq!(decisions, vec![Decision::Matched(TransactionId(1))]);
    }

    #[test]
    fn a_second_identical_purchase_is_new() {
        let decisions = run(
            &[bank("a", 5, -120, "cafe"), bank("b", 5, -120, "cafe")],
            &[local(1, 5, -120, "cafe")],
        );
        assert_eq!(
            decisions,
            vec![Decision::Matched(TransactionId(1)), Decision::New]
        );
    }

    #[test]
    fn the_same_price_every_day_does_not_shift_the_matches() {
        let locals: Vec<_> = (1..=4)
            .map(|day| local(day, day as u32, -120, "cafe bar"))
            .collect();
        // El banco los manda del más reciente al más antiguo, con uno nuevo.
        let incoming: Vec<_> = (1..=5)
            .rev()
            .map(|day| bank(&format!("k{day}"), day, -120, "bar"))
            .collect();
        let decisions = run(&incoming, &locals);
        assert_eq!(decisions[0], Decision::New);
        assert!(decisions[1..]
            .iter()
            .all(|decision| matches!(decision, Decision::Matched(_))));
    }

    #[test]
    fn a_weekend_between_both_dates_is_still_the_same_movement() {
        assert_eq!(
            run(
                &[bank("a", 9, -3_000, "x")],
                &[local(1, 6, -3_000, "gasolinera")]
            ),
            vec![Decision::Matched(TransactionId(1))]
        );
        assert_eq!(
            run(
                &[bank("a", 10, -3_000, "x")],
                &[local(1, 6, -3_000, "gasolinera")]
            ),
            vec![Decision::New]
        );
    }

    #[test]
    fn a_changed_reference_does_not_duplicate() {
        let mut already = local(1, 5, -4_512, "tienda norte");
        already.linked = true;
        let known = HashMap::from([("vieja".to_string(), Some(TransactionId(1)))]);
        let decisions = reconcile(
            &[bank("nueva", 5, -4_512, "tienda norte")],
            &[already],
            &known,
            None,
        );
        assert_eq!(decisions, vec![Decision::Matched(TransactionId(1))]);
    }

    #[test]
    fn a_repeated_price_next_day_is_not_swallowed_by_a_synced_one() {
        let mut already = local(1, 5, -120, "bar sol");
        already.linked = true;
        let known = HashMap::from([("a".to_string(), Some(TransactionId(1)))]);
        let decisions = reconcile(
            &[bank("a", 5, -120, "bar sol"), bank("b", 6, -120, "bar sol")],
            &[already],
            &known,
            None,
        );
        assert_eq!(
            decisions,
            vec![Decision::Known(Some(TransactionId(1))), Decision::New]
        );
    }

    #[test]
    fn what_the_user_deleted_stays_deleted() {
        let known = HashMap::from([("a".to_string(), None)]);
        let decisions = reconcile(&[bank("a", 5, -120, "bar")], &[], &known, None);
        assert_eq!(decisions, vec![Decision::Known(None)]);
    }

    #[test]
    fn opposite_signs_never_match() {
        assert_eq!(
            run(
                &[bank("a", 5, 4_512, "devolucion")],
                &[local(1, 5, -4_512, "compra")]
            ),
            vec![Decision::New]
        );
    }

    #[test]
    fn nothing_new_is_added_at_the_edge_of_the_period() {
        let decisions = reconcile(
            &[bank("a", 1, -120, "bar"), bank("b", 4, -120, "bar")],
            &[],
            &HashMap::new(),
            Some(date(4)),
        );
        assert_eq!(decisions, vec![Decision::Edge, Decision::New]);
    }
}
