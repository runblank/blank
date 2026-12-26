-- Every person may approve a change to what they have the right to change, such as a
-- manager adding somebody to their own group, so recording it is open to every person.
GRANT EXECUTE ON FUNCTION blank.migration_applied(bigint, uuid) TO PUBLIC;
GRANT EXECUTE ON FUNCTION blank.migration_undone(bigint, uuid) TO PUBLIC;
