-- Serving one image looks up the titles that use it.
CREATE INDEX item_artwork_artwork_idx ON media.item_artwork (artwork_id);
CREATE INDEX person_artwork_artwork_idx ON media.person_artwork (artwork_id);
CREATE INDEX credits_person_idx ON catalog.credits (person_id);
