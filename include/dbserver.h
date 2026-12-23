#pragma once
#include "model.h"

// Backup and restore. The library contains these functions only with the Cargo feature "backup".
// All text is UTF-16 and stays valid until return. Paths are absolute.
namespace LimeStore
{
struct Restore;

enum class Part
{
    Database, Table, Settings, Safety, Package,
    Rows       // After a restore of a LIME backup: a table in the database, or "ngram" for the learning.
};
enum class Status
{
    Done,
    Failed,
    Kept,      // A table of the user is not in the package. It stays.
    Ignored,   // The package has a file that this version does not know.
    Supplied,  // The installer supplies this table. The backup does not contain it.
    Absent,    // The computer has no database. A safety backup is not possible.
    Partial    // Only with Part::Rows: some rows of the package did not get into the table. See below.
};
enum class Code
{
    Ok, Busy, NoDatabase, Io, DiskFull, NotBackup, Damaged, Newer, Unsafe, TooLarge,
    OtherSchema, DatabaseBusy, Sqlite, LivePath, Upgrade,
    LiveDatabase,  // The live database is damaged, or a restore would refuse it.
    ReadOnly,      // Windows does not permit a change of the live database.
    Internal = 100
};

// A settings file or a table of the user. The role identifies it on each platform.
struct ProfileFile { Part part; Text role, name, path; };
struct Profile
{
    Text database, legacy;  // The database, and its former name for a profile without the rename.
    Text seed;              // The supplied database for the first use and for an upgrade.
    Text safety;            // The folder for the automatic backups before each restore.
    Text installed;         // The folder with the supplied tables.
    Text product, version;
    const ProfileFile* files; size_t fileCount;
    const Text* supplied; size_t suppliedCount;  // SHA-256 values of earlier supplied tables.
};

// The callback must not throw. The name is the path in the package or the path of a backup.
// After an error, the callback gets Part::Package, Status::Failed, and a technical detail.
typedef void (*Report)(void* context, Part part, Status status, Text name, Text detail);

extern "C" {
Code lime_backup_create(const Profile*, Text output, Report, void* context);
// Check a package and list its content. The live data does not change. Returns null after an error.
Restore* lime_restore_open(const Profile*, Text input, Report, void* context, Code* code);
// Write a new safety backup and restore. A DIME backup replaces the database. A LIME backup is merged into
// it, and each table has a line with Part::Rows. The detail is a list of words with a space between them:
//   added, merged, replaced, partial, not-in-package, other-columns, unknown-table: the result
//   unused: DIME only keeps the table for LIME.
//   <reason>=<rows>: the rows that the table did not take. Status::Done means that no row stayed out.
//     other-table: the package has a different table for this input method.
//     old-table: DIME took the new table, and these rows were only in the old one.
//     only-in-lime-table: the rows are in lime_cj, lime_cj5, or lime_dayi, and not in the table of DIME.
//     windows-table: the rows are from the Windows Dayi table.
//     unknown-scores: the supplied scores are not known, so the scores of the target stay.
//     only-in-tables: learning in the tables of LIME that is not in its model, for example after a downgrade.
//     supplied-pairs: pairs of the supplied LIME table without learning.
//     unknown-mark: a later version gave the phrase a state that this version does not know.
//     not-usable, wrong-type: the rows have wrong data.
//   <name>=<number> with phrases, pairs, characters, long, or signs: the numbers of the converter for "ngram".
// Status::Ignored with "interrupted-change" means that LIME did not complete its last change of the database.
// After an error, the live database has its old data. If the result is Code::Ok, the report contains the
// result for each table and each settings file. The name of the safety backup is the path of the new
// file. The detail "damaged" means that a restore refuses it. Only a restore without a failed file deletes old safety backups.
Code lime_restore_apply(Restore*, Report, void* context);
void lime_restore_close(Restore*);
}
}
