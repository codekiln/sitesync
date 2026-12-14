Argument and result shapes of the tools the live harness calls itself, with
made-up ids. Task 1.1 of the add-deploy-your-own change recorded them from
the tool schemas; tests/fixtures.rs checks the harness reads them.

The Sites plugin has no tool that writes or deletes D1 rows: its database
tools are read_database_overview and read_database_table_rows. The ChatGPT
test Site's rows come from the run's own D1 migration instead.
