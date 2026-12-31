ALTER TABLE transactions ADD COLUMN reversal_id UUID;
CREATE INDEX idx_tx_reversal ON transactions(reversal_id) WHERE reversal_id IS NOT NULL;

ALTER TABLE receipts ADD COLUMN is_bank_match_blocked BOOLEAN NOT NULL DEFAULT FALSE;
