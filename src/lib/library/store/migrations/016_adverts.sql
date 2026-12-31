ALTER TABLE tracks ADD COLUMN adverts TEXT NOT NULL DEFAULT '';
UPDATE tracks SET modified = 0;
