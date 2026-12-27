-- Run read-only on 0148. Both result sets must be empty before 0149.
SELECT status, count(*) AS runs
FROM bot_runs
WHERE status NOT IN ('placeholder_created','pending','prepared','accepted','completed','failed','cancelled')
GROUP BY status;

SELECT execution_id, count(*) AS runs
FROM bot_runs
WHERE execution_id IS NOT NULL
GROUP BY execution_id
HAVING count(*) > 1;
