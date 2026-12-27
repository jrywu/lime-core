#pragma once
#include "model.h"

// Backup, restore, and merge. The library contains these functions only with the Cargo feature "backup".
// All text is UTF-16 and stays valid until return. Paths are absolute.
namespace LimeStore
{
struct Restore;

enum class Part
{
    Database, Table, Settings, Safety, Package,
    Rows       // After a restore of a LIME backup or a merge: a table in the database, or "ngram" for the learning.
};
enum class Status
{
    Done,
    Failed,
    Kept,      // A table of the user is not in the package. It stays.
    Ignored,   // The package has a file that this version does not know.
    Supplied,  // The installer supplies this table. The backup does not contain it.
    Absent,    // Database: the package has no database, because the computer had none at the time of the safety backup. A restore
               // keeps the present database. Safety: there was no data to save.
    Partial    // Only with Part::Rows: some rows of the package did not get into the table. See below.
};
enum class Code
{
    Ok, Busy, NoDatabase, Io, DiskFull, NotBackup, Damaged, Newer, Unsafe, TooLarge,
    OtherSchema, DatabaseBusy, Sqlite, LivePath, Upgrade,
    LiveDatabase,  // The live database is damaged, or a restore would refuse it.
    ReadOnly,      // Windows does not permit a change of the live database.
    Argument = 18, // A null pointer without a permission in this file, or an impossible length. No data changed.
    // lime_model_upgrade works in another process, for example in DIME.dll. The task waited for 20 seconds, and no
    // data changed. Tell the user to try again in one minute. On a slow disk, the update can need some minutes.
    Updating = 21,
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
// The same with options. Without an option, the package is the usual backup. Another number is Code::Argument.
// - SharedFile: the package for the common file of several devices. It has no supplied row of the language model, so it is small. It has the
//   supplied tables of 行列 and 注音 with their rows in `im`, so a phone without them gets them in a merge. The usual backup does not have
//   them. DIME can restore and merge this package too, and it takes the model from Profile::seed.
// - WithoutSettings: no file with Part::Settings is in the package. A Profile without these files gives the same result.
enum BackupOption : unsigned { SharedFile = 1, WithoutSettings = 2 };
Code lime_backup_create_with(const Profile*, Text output, unsigned options, Report, void* context);
// Check a package and list its content. The live data does not change. Returns null after an error.
Restore* lime_restore_open(const Profile*, Text input, Report, void* context, Code* code);
// Write a new safety backup and restore. A DIME backup replaces the database, see also lime_restore_merge. A LIME backup is merged into
// it, and each table has a line with Part::Rows. The detail is a list of words with a space between them:
//   removed: the user removed this input method in LIME, and it goes away here too. dayi, array, array40, phonetic and cj have an own
//   place in DIME and stay. The line table_decision has the new decisions. DIME keeps all of them for the next device.
//   added, merged, replaced, partial, not-in-package, converted-before, other-columns, unknown-table: the result
//   newer-list: only for "related". A later version wrote the list of the supplied pairs, so no pair changed. The status
//   is Failed.
//   unused: DIME only keeps the table for LIME.
//   unknown-table: the package has tables with rows that this version does not know, for example of a later version. All of them have
//   one line with the name "other-tables", the status Ignored, and tables=<number>. The names are not in the report, because the
//   package can have each text there. Nothing of these tables got into the database. A table without rows does not count.
//   <reason>=<rows>, a warning: the rows that the table did not take. The status is Partial.
//     other-table: the package has a different table for this input method.
//     old-table: DIME took the new table, and these rows were only in the old one.
//     unknown-scores: the supplied scores are not known, so the scores of the target stay.
//     only-in-tables: learning in the tables of LIME that is not in its model, for example after a downgrade.
//     unknown-mark: a later version gave the phrase a state that this version does not know. An added or a removed phrase is
//       known, and the newer decision of the user wins.
//     unknown-column: the rows have a value in a column that this version does not know. The other values of these rows got
//       into the table.
//     not-usable, wrong-type: the rows have wrong data.
//     unknown-table=<rows>: only for "related". The package has pairs of a table that the library does not know, and no list.
//       These pairs have another basescore, but the user probably did not edit them. They take the supplied basescore.
//   <reason>=<rows>, information: a complete merge can have these numbers too, so the status stays Done.
//     only-in-lime-table: the rows are in lime_cj, lime_cj5, or lime_dayi, and not in the table of DIME.
//     windows-table: the rows are from the Windows Dayi table.
//     supplied-pairs: pairs of the supplied LIME table without learning.
//     deleted-pairs: pairs of the package or new supplied pairs that stay out, because the user deleted them before.
//     placed-pairs: pairs that got a new basescore for their old place.
//       Only lime_related_update and lime_model_renew use this word.
//     removed, kept-for-user: supplied rows that a new model does not have. Only lime_model_renew uses these words.
//     larger-score: the target keeps its larger score. The package has a lower score for the same row.
//   <name>=<number> with phrases, pairs, characters, long, or signs: the numbers of the converter for "ngram".
//     long: rows of phrases with more than eight characters. They stay out of "ngram". Tell the user if the number is not 0.
//     own-pairs: pairs without a use that the user made in `related`. They are in `pair_decision` now.
//     deleted-pairs: supplied pairs that the user deleted in LIME 6. The next words do not give them, except if the user of this
//       database uses the pair.
// A LIME package can have the rollback journal of a change that LIME did not complete. The line of this file says:
//   Status::Done with "repaired": SQLite used the journal to repair the copy of the package before the merge.
//   Status::Ignored with "interrupted-change": the journal was not safe or not usable. The merge continued without
//   it, because the database passed the check.
// If such a package is damaged, the text of the error ends with the name of the journal and one of these words.
// A package for DIME can lack the supplied rows of the model. The restore then takes them from Profile::seed. If the seed is
// missing or has no model, lime_restore_open gives Code::Upgrade with the detail "supplied model", and nothing changes.
// The user can select a word in another application during the restore. Then a second safety backup has this word, and it is on the
// disk before the database changes. If a safety backup fails, the report has Part::Safety with Status::Failed, and the database stays.
// Another program can change a table or the settings after the safety backup. Then the restore does not replace the file. Its report has
// Status::Failed with the detail "changed".
// After an error, the live database has its old data. If the result is Code::Ok, the report contains the
// result for each table and each settings file. The name of the safety backup is the path of the new
// file. The detail "damaged" means that a restore refuses it. Only a restore without a failed file deletes old safety backups.
Code lime_restore_apply(Restore*, Report, void* context);
// Merge the package into the live database. Nothing of the user goes away. The package can be from DIME, LIME 6 or LIME 7. It has the same
// safety backup, the same report with Part::Rows, and the same results as lime_restore_apply. A second merge of the same package changes
// nothing. For a LIME package, both functions do the same.
// - Learning: all learned words of both sides are there. For each use, the larger number counts and never the sum.
// - Added and removed phrases, and deleted pairs: the later decision of the user counts. A removed phrase of the package goes away here too,
//   if its removal is later. A word that this user deleted does not come back, except if the other user added it later.
// - Tables: no present row moves or goes away. The supplied tables and the language model of this computer stay. A row that LIME learned for
//   cj goes behind all rows of its code. The kept tables of LIME, for example lime_cj, get the new rows with their own `basescore`. DIME keeps
//   lime_phonetic and lime_array only if the user of LIME changed or added a row there.
// - 自建詞庫, the files with a role that ends with "-custom" or "-custom-table": each present line stays in its place, and each missing line
//   goes to the end. The status is Done with the detail "added <number of lines>". Without such a file here, the file of the package is
//   new. This is also the rule for "generic-main", but a present file with other content stays. If another program changed the file at the
//   same moment, it stays, with the status Failed and the detail "changed". A second merge then adds the lines.
// - Settings and other table files: they stay as they are. A file of the package with other content has the status Ignored and the detail
//   "not-merged". lime_restore_apply can take it. A file with equal content has the status Kept.
// If the package has no database, the result is Code::NoDatabase, and nothing changes.
Code lime_restore_merge(Restore*, Report, void* context);
void lime_restore_close(Restore*);
}
}
