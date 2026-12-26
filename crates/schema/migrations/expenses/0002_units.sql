-- Plan line 53: a category may have a unit and a unit price (per mile, per night).
-- The expense keeps the price of the moment it was entered, so a later change of the category
-- changes nothing old.
ALTER TABLE expense_categories ADD COLUMN unit TEXT;
ALTER TABLE expense_categories ADD COLUMN unit_price INTEGER; -- dec4

ALTER TABLE expenses ADD COLUMN quantity INTEGER; -- dec4
ALTER TABLE expenses ADD COLUMN unit TEXT;
ALTER TABLE expenses ADD COLUMN unit_price INTEGER; -- dec4
