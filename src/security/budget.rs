use serde::{Deserialize, Serialize};
use std::sync::Mutex;

pub const UNLIMITED: i64 = i64::MAX;
pub const COST_MICROS_UNIT: i64 = 1_000_000;
const BUDGET_MARGIN_PERCENT: i64 = 5;
const BUDGET_MARGIN_MIN_TOKENS: i64 = 20_000;
const BUDGET_MARGIN_MIN_TURNS: i64 = 2;
const BUDGET_MARGIN_MIN_COST_MICROS: i64 = 20_000;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Budget {
    pub tokens: i64,
    pub turns: i64,
    pub cost_micros: i64,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Spend {
    pub tokens: i64,
    pub turns: i64,
    pub cost_micros: i64,
}

impl Budget {
    pub fn new(tokens: i64, turns: i64, cost_micros: i64) -> Self {
        Self {
            tokens: if tokens <= 0 { UNLIMITED } else { tokens },
            turns: if turns <= 0 { UNLIMITED } else { turns },
            cost_micros: if cost_micros <= 0 { UNLIMITED } else { cost_micros },
        }
    }

    pub fn unlimited() -> Self {
        Self {
            tokens: UNLIMITED,
            turns: UNLIMITED,
            cost_micros: UNLIMITED,
        }
    }

    pub fn remaining(&self, spend: Spend) -> Budget {
        Budget {
            tokens: left(self.tokens, spend.tokens),
            turns: left(self.turns, spend.turns),
            cost_micros: left(self.cost_micros, spend.cost_micros),
        }
    }

    pub fn wrapup_margin(&self) -> Budget {
        let margin = |cap: i64, floor: i64| -> i64 {
            if cap == UNLIMITED {
                0
            } else {
                (cap / 100 * BUDGET_MARGIN_PERCENT).max(floor).min(cap / 2)
            }
        };
        Budget {
            tokens: margin(self.tokens, BUDGET_MARGIN_MIN_TOKENS),
            turns: margin(self.turns, BUDGET_MARGIN_MIN_TURNS),
            cost_micros: margin(self.cost_micros, BUDGET_MARGIN_MIN_COST_MICROS),
        }
    }

    pub fn is_exhausted(&self, spend: Spend) -> bool {
        (self.tokens != UNLIMITED && spend.tokens >= self.tokens)
            || (self.turns != UNLIMITED && spend.turns >= self.turns)
            || (self.cost_micros != UNLIMITED && spend.cost_micros >= self.cost_micros)
    }

    pub fn in_wrapup_zone(&self, spend: Spend) -> bool {
        let rem = self.remaining(spend);
        let margin = self.wrapup_margin();
        (self.tokens != UNLIMITED && rem.tokens <= margin.tokens)
            || (self.turns != UNLIMITED && rem.turns <= margin.turns)
            || (self.cost_micros != UNLIMITED && rem.cost_micros <= margin.cost_micros)
    }
}

fn left(cap: i64, spent: i64) -> i64 {
    if cap == UNLIMITED {
        UNLIMITED
    } else {
        (cap - spent).max(0)
    }
}

pub fn parse_cost_micros(raw: Option<&str>) -> i64 {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return 0;
    };
    let Ok(val) = s.parse::<f64>() else {
        return 0;
    };
    if val <= 0.0 || !val.is_finite() {
        return 0;
    }
    (val * COST_MICROS_UNIT as f64).round() as i64
}

/// Thread-safe hierarchical budget ledger for a task.
pub struct BudgetLedger {
    task_budget: Budget,
    intent_budget: Budget,
    spend: Mutex<Spend>,
}

impl BudgetLedger {
    pub fn new(task_budget: Budget, intent_budget: Budget, restored: Spend) -> Self {
        Self {
            task_budget,
            intent_budget,
            spend: Mutex::new(restored),
        }
    }

    pub fn record(&self, tokens: i64, cost_micros: i64) {
        let mut s = self.spend.lock().unwrap();
        s.tokens = s.tokens.saturating_add(tokens.max(0));
        s.turns = s.turns.saturating_add(1);
        s.cost_micros = s.cost_micros.saturating_add(cost_micros.max(0));
    }

    pub fn spend(&self) -> Spend {
        *self.spend.lock().unwrap()
    }

    pub fn can_start_worker(&self) -> bool {
        let s = self.spend();
        !self.task_budget.in_wrapup_zone(s) && !self.task_budget.is_exhausted(s)
    }

    pub fn is_exhausted(&self) -> bool {
        self.task_budget.is_exhausted(self.spend())
    }

    pub fn intent_budget(&self) -> Budget {
        let rem = self.task_budget.remaining(self.spend());
        Budget {
            tokens: self.intent_budget.tokens.min(rem.tokens),
            turns: self.intent_budget.turns.min(rem.turns),
            cost_micros: self.intent_budget.cost_micros.min(rem.cost_micros),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_budget_ledger_wrapup() {
        let b = Budget::new(100_000, 20, parse_cost_micros(Some("2.00")));
        let ledger = BudgetLedger::new(b, Budget::new(30_000, 8, 0), Spend::default());
        assert!(ledger.can_start_worker());
        ledger.record(85_000, 500_000);
        // 15,000 remaining <= 20,000 wrapup floor -> stop dispatching workers
        assert!(!ledger.can_start_worker());
        assert!(!ledger.is_exhausted());
        ledger.record(20_000, 0);
        assert!(ledger.is_exhausted());
    }
}
