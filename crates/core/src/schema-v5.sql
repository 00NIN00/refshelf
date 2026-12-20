ALTER TABLE cards ADD COLUMN last_own_path TEXT CHECK (
    last_own_path IS NULL OR (
        substr(last_own_path, 1, 6) = 'media/'
        AND instr(last_own_path || '/', '//') = 0
        AND instr(last_own_path || '/', '/./') = 0
        AND instr(last_own_path || '/', '/../') = 0
        AND instr(last_own_path, char(92)) = 0
        AND instr(last_own_path, ':') = 0
        AND instr(last_own_path, char(0)) = 0
    )
);
