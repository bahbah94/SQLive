#include <stdio.h>
#include <unistd.h>

void handle_request(int user_id) {
    printf("Processing user %d\n", user_id);
    usleep(100000);
}

int main() {
    for (int i = 0; i < 1000; i++) {
        handle_request(i);
        usleep(10000);
    }
    return 0;
}