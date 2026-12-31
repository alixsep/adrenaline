ALTER TABLE tracks ADD COLUMN bpm INTEGER;
UPDATE tracks SET modified = 0;
