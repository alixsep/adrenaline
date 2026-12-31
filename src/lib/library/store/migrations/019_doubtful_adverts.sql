ALTER TABLE tracks ADD COLUMN doubtful_adverts TEXT NOT NULL DEFAULT '{}';
UPDATE tracks SET modified = 0 WHERE adverts != '';
