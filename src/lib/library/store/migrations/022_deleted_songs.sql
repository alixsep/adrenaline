-- When a deleted song had been added, which is gone from the library with it.
ALTER TABLE changes ADD COLUMN added INTEGER;
