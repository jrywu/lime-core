# Purpose: download one file for a build script, and repeat the download after an error of the server or of the network.
# Use: from download_file import download. The other scripts in this folder call it. It has no command line.
#   The caller checks the SHA-256 of the bytes.
import http.client
import time
import urllib.error
import urllib.request

# The seconds before the second, the third, and the fourth attempt
PAUSES = (5, 20, 60)


def download(address):
    """The bytes of the file. Another attempt cannot help if the server answers with 4xx, except 408 and 429."""
    # The server of Unicode refuses the default name of Python.
    request = urllib.request.Request(address, headers={"User-Agent": "Mozilla/5.0"})
    for pause in (*PAUSES, None):
        try:
            with urllib.request.urlopen(request, timeout=60) as answer:
                return answer.read()
        except (OSError, http.client.HTTPException) as error:
            final = isinstance(error, urllib.error.HTTPError) and error.code < 500 and error.code not in (408, 429)
            if final or pause is None:
                raise
            print(f"{address}: {error}. The next attempt starts in {pause} seconds.", flush=True)
            time.sleep(pause)
