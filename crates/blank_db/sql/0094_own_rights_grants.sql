-- Functions that run with Blank's own rights are opened by name, never to everyone
-- by accident. The people's own hand changes and proposals need four of them; the
-- workspace's own structure changes are only recorded for role org.

REVOKE ALL ON FUNCTION blank.migration_applied(bigint, uuid) FROM PUBLIC;
REVOKE ALL ON FUNCTION blank.migration_undone(bigint, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION blank.migration_applied(bigint, uuid) TO org;
GRANT EXECUTE ON FUNCTION blank.migration_undone(bigint, uuid) TO org;

REVOKE ALL ON FUNCTION blank.proposal_approved(bigint, uuid, jsonb) FROM PUBLIC;
REVOKE ALL ON FUNCTION blank.proposal_undone(bigint, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION blank.proposal_approved(bigint, uuid, jsonb) TO PUBLIC;
GRANT EXECUTE ON FUNCTION blank.proposal_undone(bigint, uuid) TO PUBLIC;

REVOKE ALL ON FUNCTION blank.hand_change_kept(bigint, uuid, jsonb, integer) FROM PUBLIC;
REVOKE ALL ON FUNCTION blank.hand_change_undone(bigint, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION blank.hand_change_kept(bigint, uuid, jsonb, integer) TO PUBLIC;
GRANT EXECUTE ON FUNCTION blank.hand_change_undone(bigint, uuid) TO PUBLIC;

REVOKE ALL ON FUNCTION blank.list_look(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION blank.list_look(text) TO PUBLIC;
